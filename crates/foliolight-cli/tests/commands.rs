// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Runs the program the way a script would.

#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The SHA-256 of "hello\n", from `shasum -a 256`.
const HELLO: &str = "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03";

struct Ran {
    exit: i32,
    out: String,
    err: String,
}

fn run(settings: &Path, args: &[&str]) -> Ran {
    let done = Command::new(env!("CARGO_BIN_EXE_foliolight-cli"))
        .arg("--config")
        .arg(settings)
        .args(args)
        .output()
        .unwrap();
    Ran {
        exit: done.status.code().unwrap(),
        out: String::from_utf8(done.stdout).unwrap(),
        err: String::from_utf8(done.stderr).unwrap(),
    }
}

/// With `--json`, standard output is one JSON document and nothing else.
fn run_json(settings: &Path, args: &[&str]) -> (i32, Value) {
    let ran = run(settings, &[args, &["--json"]].concat());
    assert_eq!(ran.err, "");
    (ran.exit, serde_json::from_str(&ran.out).unwrap())
}

fn library() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library");
    path.canonicalize().unwrap()
}

/// Settings with one library.
fn settings(path: &Path) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    // JSON strings are YAML strings, so Windows paths need no other care.
    let text = format!(
        "libraries:\n  - id: sample\n    name: Sample\n    path: {}\n",
        json!(path)
    );
    std::fs::write(folder.path().join("config.yaml"), text).unwrap();
    folder
}

#[test]
fn detect_names_the_format_and_oscal_model() {
    let set = settings(&library());
    let file = library().join("Aster Example Cloud/SSP/ssp-2026-10.json");
    let (exit, value) = run_json(set.path(), &["detect", file.to_str().unwrap()]);
    let expected = json!({
        "schema": "foliolight/cli-output/v1",
        "command": "detect",
        "ok": true,
        "data": {
            "format": "JSON",
            "oscal": {"model": "system-security-plan", "version": "1.1.2"},
            "recognition": value["data"]["recognition"],
            "views": value["data"]["views"],
            "chosen": "builtin:oscal/ssp",
            "saved": false,
        },
        "warnings": [],
        "errors": [],
    });
    assert_eq!((exit, value), (0, expected));
}

#[test]
fn a_missing_file_and_a_wrong_command_have_their_own_exit_codes() {
    let set = settings(&library());
    let (exit, value) = run_json(set.path(), &["detect", "no-such-file.json"]);
    assert_eq!((exit, &value["ok"]), (5, &json!(false)));
    assert_eq!(value["errors"][0]["code"], "NOT_FOUND");
    assert_eq!(run(set.path(), &["explode"]).exit, 2);
    assert_eq!(run(set.path(), &["library", "verify", "nope"]).exit, 5);
}

#[test]
fn verify_reports_what_a_reviewer_should_know() {
    let set = settings(&library());
    let (exit, value) = run_json(set.path(), &["library", "verify", "sample"]);
    assert_eq!(exit, 0);
    let found = &value["data"]["libraries"][0];
    assert_eq!((&found["csps"], &found["unmapped"]), (&json!(3), &json!(1)));
    let warnings = value["warnings"].as_array().unwrap();
    let unmapped = json!({
        "code": "LIB_UNMAPPED_FOLDER",
        "message": "This folder is not mapped to a document type",
        "path": "Brightwater Example Hosting/Misc 2",
    });
    assert!(warnings.contains(&unmapped), "{warnings:?}");
}

#[test]
fn an_unreachable_library_is_an_error() {
    let set = settings(&library().join("not-here"));
    let (exit, value) = run_json(set.path(), &["library", "verify"]);
    assert_eq!(
        (exit, &value["errors"][0]["code"]),
        (3, &json!("LIB_UNREADABLE"))
    );
    let doctor = run(set.path(), &["doctor", "--quiet"]);
    assert_eq!((doctor.exit, doctor.out.as_str()), (1, ""));
    assert!(doctor.err.contains("This library cannot be read"));
}

#[test]
fn hashes_are_printed_and_compared() {
    let folder = tempfile::tempdir().unwrap();
    let set = folder.path();
    let file = set.join("a.txt");
    std::fs::write(&file, "hello\n").unwrap();
    let name = file.to_str().unwrap();
    assert_eq!(run(set, &["hash", name]).out, format!("{HELLO}  {name}\n"));
    let expect = |hash: &str| run(set, &["hash", name, "--expect", hash]).exit;
    assert_eq!(expect(HELLO), 0);
    assert_eq!(expect(&HELLO.to_uppercase()), 0);
    assert_eq!(expect(&HELLO.replace('5', "6")), 4);
    // An MD5 hash is refused, never compared.
    assert_eq!(expect("b1946ac92492d2347c6235b4d2611184"), 2);
}

#[test]
fn a_list_reports_changed_missing_and_unsafe_files() {
    let folder = tempfile::tempdir().unwrap();
    let set = folder.path();
    std::fs::write(set.join("a.txt"), "hello\n").unwrap();
    std::fs::write(set.join("b.txt"), "changed\n").unwrap();
    let list = set.join("SHA256SUMS");
    let sums = list.to_str().unwrap();
    std::fs::write(&list, format!("{HELLO}  a.txt\n")).unwrap();
    assert_eq!(run(set, &["hash", "--sums", sums]).exit, 0);
    std::fs::write(
        &list,
        format!("{HELLO}  a.txt\n{HELLO} *b.txt\n{HELLO}  gone.txt\n{HELLO}  ../out.txt\n"),
    )
    .unwrap();
    let (exit, value) = run_json(set, &["hash", "--sums", sums]);
    let codes: Vec<_> = value["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["code"].clone())
        .collect();
    assert_ne!(exit, 0);
    let mut codes: Vec<_> = codes.iter().map(|c| c.as_str().unwrap()).collect();
    codes.sort_unstable();
    assert_eq!(codes, ["HASH_MISMATCH", "NOT_FOUND", "UNSAFE_PATH"]);

    // A mark some editors add must not hide the first line, and a line that
    // names nothing is not a pass.
    std::fs::write(&list, format!("\u{feff}{HELLO}  b.txt\n")).unwrap();
    assert_ne!(run(set, &["hash", "--sums", sums]).exit, 0);
    std::fs::write(&list, format!("{HELLO}  ./\n")).unwrap();
    let (_, value) = run_json(set, &["hash", "--sums", sums]);
    assert_eq!(value["errors"][0]["code"], "UNSAFE_PATH");
}

/// A link in the folder could lead to any file on the computer.
#[cfg(unix)]
#[test]
fn a_hash_list_does_not_follow_links() {
    let dir = tempfile::tempdir().unwrap();
    let set = dir.path().join("set");
    std::fs::create_dir(&set).unwrap();
    std::fs::write(dir.path().join("secret.txt"), "hello\n").unwrap();
    std::os::unix::fs::symlink(dir.path().join("secret.txt"), set.join("a.txt")).unwrap();
    let list = set.join("SHA256SUMS");
    std::fs::write(&list, format!("{HELLO}  a.txt\n")).unwrap();
    let (_, value) = run_json(dir.path(), &["hash", "--sums", list.to_str().unwrap()]);
    assert_eq!(value["errors"][0]["code"], "UNSAFE_PATH");
}

/// The library's own file is not trusted to turn links on, and links that lead
/// back into the library must not make the check run without end.
#[cfg(unix)]
#[test]
fn links_in_a_library_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library");
    std::fs::create_dir_all(root.join("Aster/SSP")).unwrap();
    std::fs::write(root.join("Aster/SSP/x.json"), "{}").unwrap();
    for name in ["one", "two", "three"] {
        std::os::unix::fs::symlink(&root, root.join("Aster").join(name)).unwrap();
    }
    let rules =
        "apiVersion: foliolight/library/v1\nfollowLinks: within-root\nlimits:\n  maxDepth: 32\n";
    std::fs::write(root.join("foliolight-library.yaml"), rules).unwrap();
    let untrusting = settings(&root);
    let (_, value) = run_json(untrusting.path(), &["library", "verify", "sample"]);
    assert!(value.to_string().contains("allow links"), "{value}");

    let file = untrusting.path().join("config.yaml");
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str("    followLinks: within-root\n");
    std::fs::write(&file, text).unwrap();
    let (_, value) = run_json(untrusting.path(), &["library", "verify", "sample"]);
    let repeats = value.to_string().matches("LIB_LINK_REPEATED").count();
    assert_eq!(repeats, 3, "{value}");
}

#[test]
fn a_settings_file_with_another_name_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mine.yaml");
    std::fs::write(&file, "ui:\n  theme: dark\n").unwrap();
    assert_eq!(run(&file, &["doctor"]).exit, 2);
}

#[test]
fn detect_with_fit_says_what_differs() {
    let set = settings(&library());
    let file = set.path().join("plan.json");
    let text = std::fs::read_to_string(library().join("Aster Example Cloud/SSP/ssp-2026-10.json"))
        .unwrap();
    let mut plan: Value = serde_json::from_str(&text).unwrap();
    plan["system-security-plan"]
        .as_object_mut()
        .unwrap()
        .remove("control-implementation");
    std::fs::write(&file, plan.to_string()).unwrap();
    let ran = run(set.path(), &["detect", "--fit", file.to_str().unwrap()]);
    assert_eq!(ran.exit, 0, "{}", ran.err);
    assert!(
        ran.out.contains("Fit:     the view does not fit"),
        "{}",
        ran.out
    );
    assert!(ran.out.contains("Structure check against"), "{}", ran.out);
    assert!(ran.out.contains("control-implementation"), "{}", ran.out);

    let (_, value) = run_json(set.path(), &["detect", "--fit", file.to_str().unwrap()]);
    assert_eq!(value["data"]["fit"]["outcome"], "does-not-fit");
    assert!(
        !value["data"]["check"]["issues"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn detect_names_the_view_saved_for_the_folder() {
    let set = settings(&library());
    let config = set.path().join("config.yaml");
    let mut text = std::fs::read_to_string(&config).unwrap();
    text.push_str(
        "schemaBindings:\n  - match: { library: sample, csp: Aster Example Cloud, folder: SSP }\n    \
         schema: builtin:oscal/catalog\n",
    );
    std::fs::write(&config, text).unwrap();
    let file = library().join("Aster Example Cloud/SSP/ssp-2026-10.json");
    let ran = run(set.path(), &["detect", file.to_str().unwrap()]);
    assert!(
        ran.out
            .contains("builtin:oscal/catalog (saved for this folder)"),
        "{}{}",
        ran.out,
        ran.err
    );
}

#[test]
fn a_view_file_is_checked_with_line_and_column() {
    let set = settings(&library());
    let good = set.path().join("good.view.yaml");
    std::fs::write(
        &good,
        "apiVersion: foliolight/view-schema/v1\n\
         metadata: { id: mine/notes, version: 1.0.0 }\n\
         colour: red\n\
         sections:\n  - { id: main, layout: fields, source: /, fields: [ { path: title } ] }\n",
    )
    .unwrap();
    // It builds on the one above, which is given on the same line.
    let more = set.path().join("more.view.yaml");
    std::fs::write(
        &more,
        "apiVersion: foliolight/view-schema/v1\n\
         metadata: { id: mine/more, version: 1.0.0 }\n\
         extends: mine/notes@^1\n",
    )
    .unwrap();
    let bad = set.path().join("bad.view.yaml");
    std::fs::write(
        &bad,
        "apiVersion: foliolight/view-schema/v1\n\
         metadata: { id: mine/bad, version: 1.0.0 }\n\
         sections:\n  - id: main\n    layout: tables\n",
    )
    .unwrap();
    let (good, more, bad) = (
        good.to_str().unwrap(),
        more.to_str().unwrap(),
        bad.to_str().unwrap(),
    );

    let ran = run(set.path(), &["schema", "validate", good, more]);
    assert_eq!(ran.exit, 0, "{}{}", ran.out, ran.err);
    assert!(ran.out.contains("good.view.yaml: valid (1 warning)"));
    assert!(ran.out.contains("line 3, column 9"), "{}", ran.out);

    let ran = run(set.path(), &["schema", "validate", "--strict", good]);
    assert_eq!(ran.exit, 3);

    let (exit, value) = run_json(set.path(), &["schema", "validate", good, bad]);
    assert_eq!(exit, 3);
    let files = value["data"]["files"].as_array().unwrap();
    assert_eq!(files[0]["ok"], true);
    assert_eq!(files[1]["errors"].as_array().unwrap().len(), 1, "{value}");
    assert_eq!(files[1]["errors"][0]["line"], 5);
    assert_eq!(value["errors"][0]["code"], "VIEW_INVALID");

    let gone = set.path().join("gone.view.yaml");
    let ran = run(set.path(), &["schema", "validate", gone.to_str().unwrap()]);
    assert_eq!(ran.exit, 5);
}

#[test]
fn a_view_is_drafted_from_a_sample() {
    let set = settings(&library());
    let folder = tempfile::tempdir().unwrap();
    let sample = folder.path().join("Vendor export.json");
    std::fs::write(
        &sample,
        r#"{"title": "x", "items": [{"id": 1, "state": "a"}]}"#,
    )
    .unwrap();
    let out = folder.path().join("vendor.view.yaml");
    let (sample, out) = (sample.to_str().unwrap(), out.to_str().unwrap());
    let args = ["schema", "infer", sample, "--out", out, "--install"];
    let ran = run(set.path(), &args);
    assert_eq!(ran.exit, 0, "{}", ran.err);
    assert!(
        ran.out
            .starts_with("Drafted 2 sections, 1 table (2 columns). Wrote "),
        "{}",
        ran.out
    );
    assert_eq!(
        run(set.path(), &["schema", "validate", "--strict", out]).exit,
        0
    );
    // It is in use at once.
    let (_, found) = run_json(set.path(), &["detect", sample, "--fit"]);
    assert_eq!(found["data"]["views"][0]["id"], "local/vendor-export");
    assert_eq!(found["data"]["fit"]["outcome"], "fits");
    // Nothing is replaced.
    let (exit, again) = run_json(set.path(), &args);
    assert_eq!(
        (exit, again["errors"][0]["code"].as_str()),
        (7, Some("NOT_WRITABLE"))
    );
    let other = folder.path().join("other.yaml");
    let args = [
        "schema",
        "infer",
        sample,
        "--install",
        "--out",
        other.to_str().unwrap(),
    ];
    assert_eq!(run(set.path(), &args).exit, 7);
    let id = folder.path().join("id.yaml");
    let args = [
        "schema",
        "infer",
        sample,
        "--id",
        "../x",
        "--out",
        id.to_str().unwrap(),
    ];
    assert_eq!(run(set.path(), &args).exit, 2);
    assert!(!id.exists());
}

fn example(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/examples");
    path.canonicalize().unwrap().join(name)
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

const DASHBOARD: &str = "example-publisher.vuln-report-dashboard";

#[test]
fn the_example_packs_install_and_show_their_samples() {
    let set = tempfile::tempdir().unwrap();
    let samples = [
        (DASHBOARD, "docs/sample-report.json", "vuln-report"),
        (
            "example-publisher.program-json-artifacts",
            "docs/sample-notice.json",
            "change-notice",
        ),
    ];
    for (name, sample, view) in samples {
        let folder = example(name);
        let folder = folder.to_str().unwrap();
        let (exit, hashed) = run_json(set.path(), &["pack", "hash", folder]);
        assert_eq!((exit, &hashed["data"]["changed"]), (0, &json!(false)));
        let sample = example(name).join(sample);
        let detect = ["detect", "--fit", sample.to_str().unwrap()];
        let before = run_json(set.path(), &detect).1["data"].to_string();
        assert!(!before.contains(view), "{before}");
        assert_eq!(run(set.path(), &["pack", "install", folder]).exit, 4);
        let install = ["pack", "install", folder, "--allow-unsigned"];
        assert_eq!(run(set.path(), &install).exit, 0);
        let after = run(set.path(), &detect).out;
        let used = format!("example-publisher/{view} 1.0.0 (would be used)");
        assert!(after.contains(&used), "{after}");
        assert!(after.contains("the view fits"), "{after}");
    }
    let (exit, checked) = run_json(set.path(), &["pack", "verify"]);
    assert_eq!(exit, 0);
    assert_eq!(checked["data"]["packs"].as_array().unwrap().len(), 2);
    assert_eq!(checked["warnings"].as_array().unwrap().len(), 2);
    let id = "example-publisher/vuln-report-dashboard";
    assert_eq!(run(set.path(), &["pack", "remove", id]).exit, 0);
    assert_eq!(run(set.path(), &["pack", "remove", id]).exit, 5);
    assert_eq!(run(set.path(), &["pack", "remove", "../../x"]).exit, 5);
}

#[test]
fn a_signed_pack_is_checked_and_a_changed_one_refused() {
    let set = tempfile::tempdir().unwrap();
    let from = tempfile::tempdir().unwrap();
    let folder = from.path().join("pack");
    copy(&example(DASHBOARD), &folder);
    // A key made for this run and thrown away.
    let pair =
        minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    let sums = std::fs::File::open(folder.join("SHA256SUMS")).unwrap();
    let made = minisign::sign(Some(&pair.pk), &pair.sk, sums, None, Some("test key")).unwrap();
    std::fs::write(folder.join("SHA256SUMS.minisig"), made.to_string()).unwrap();
    let key = from.path().join("key.pub");
    std::fs::write(&key, pair.pk.to_box().unwrap().to_string()).unwrap();
    let at = folder.to_str().unwrap();
    let key = key.to_str().unwrap();

    let (exit, found) = run_json(set.path(), &["pack", "validate", at]);
    assert_eq!((exit, &found["data"]["reason"]), (0, &json!("unknown-key")));
    let install = ["pack", "install", at, "--trust-key", key];
    let done = run(set.path(), &install);
    assert_eq!(done.exit, 0, "{}", done.err);
    assert!(
        done.out.contains("Signature verified: example-publisher."),
        "{}",
        done.out
    );

    // Take the key back: the pack is still there and no longer used.
    let store = std::fs::read_to_string(set.path().join("trust.yaml")).unwrap();
    let id = store
        .split("keyId: ")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    let id = id.trim_matches(['"', '\'']);
    assert_eq!(run(set.path(), &["trust", "revoke-key", id]).exit, 0);
    assert_eq!(run(set.path(), &["pack", "verify"]).exit, 4);
    assert_eq!(run(set.path(), &["trust", "revoke-key", "0123"]).exit, 5);

    std::fs::write(folder.join("docs/README.md"), "changed").unwrap();
    let ran = run(set.path(), &["pack", "validate", at]);
    assert_eq!(ran.exit, 4);
    assert!(ran.err.contains("docs/README.md"), "{}", ran.err);
    std::fs::write(folder.join("run.js"), "1").unwrap();
    assert_eq!(run(set.path(), &["pack", "validate", at]).exit, 3);
}

#[test]
fn a_policy_that_forbids_unsigned_packs_is_obeyed() {
    let set = tempfile::tempdir().unwrap();
    let policy = set.path().join("shared/Foliolight");
    std::fs::create_dir_all(&policy).unwrap();
    let text = "apiVersion: foliolight/policy/v1\ntrust: {allowUnsignedPacks: false, allowUserKeys: false}\n";
    std::fs::write(policy.join("foliolight-policy.yaml"), text).unwrap();
    let at = example(DASHBOARD);
    let at = at.to_str().unwrap();
    for args in [
        &["pack", "install", at, "--allow-unsigned"][..],
        &["trust", "pin", at],
    ] {
        assert_eq!(run_with_policy(set.path(), args), Some(6), "{args:?}");
    }
    // Installed before the policy came.
    copy(&example(DASHBOARD), &installed(set.path()));
    let verify = |set: &Path| run_with_policy(set, &["pack", "verify"]);
    assert_eq!(verify(set.path()), Some(6));
}

fn installed(set: &Path) -> PathBuf {
    set.join("packs/example-publisher/vuln-report-dashboard/1.0.0")
}

fn run_with_policy(set: &Path, args: &[&str]) -> Option<i32> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_foliolight-cli"));
    command.env("ProgramData", set.join("shared"));
    command.arg("--config").arg(set).args(args);
    command.output().unwrap().status.code()
}

/// One system with two versions, and comments made on the first of them.
fn commented() -> (tempfile::TempDir, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let poam = folder.path().join("Cobalt/POAM");
    std::fs::create_dir_all(&poam).unwrap();
    let from = library().join("Cobalt Example Systems/POAM");
    for name in ["poam-v1-2026-07.yaml", "poam-v2-2026-08.yaml"] {
        std::fs::copy(from.join(name), poam.join(name)).unwrap();
    }
    let one = |id: &str, anchor: &str, status: &str, text: &str| {
        format!(
            "  - id: {id}\n    anchor: {anchor}\n    status: {status}\n    author: A. Reviewer\n    \
             created: 2026-08-03T10:00:00Z\n    updated: 2026-08-03T10:00:00Z\n    text: {text}\n    \
             excerpt: Kept words\n    seenIn:\n      - {{file: poam-v1-2026-07.yaml, sha256: \"\", state: attached, at: 2026-08-03T10:00:00Z}}\n"
        )
    };
    let text = [
        "apiVersion: foliolight/comments/v1\nkind: CommentStore\ncomments:\n".to_owned(),
        one("c1", "{kind: file}", "open", "\"=1+1\""),
        one(
            "c2",
            "{kind: json-pointer, value: /no/such/place}",
            "resolved",
            "Gone",
        ),
    ];
    std::fs::write(poam.join(".foliolight-comments.yaml"), text.concat()).unwrap();
    let set = settings(folder.path());
    (folder, set)
}

#[test]
fn comments_are_listed_with_their_state_in_the_newest_version() {
    let (folder, set) = commented();
    let (exit, value) = run_json(set.path(), &["comments", "list", "sample"]);
    assert_eq!(exit, 0, "{value}");
    let all = value["data"]["comments"].as_array().unwrap();
    let state = |i: usize| all[i]["resolved"]["state"].as_str().unwrap();
    assert_eq!((all.len(), state(0), state(1)), (2, "attached", "orphaned"));
    assert_eq!(all[0]["resolved"]["file"], "poam-v2-2026-08.yaml");
    assert!(all[0].get("excerpt").is_none());

    for (args, found) in [
        (vec!["--state", "orphaned"], "c2"),
        (vec!["--status", "open"], "c1"),
        (
            vec!["--csp", "Cobalt", "--type", "POAM", "--status", "resolved"],
            "c2",
        ),
    ] {
        let args = [vec!["comments", "list", "sample"], args].concat();
        let ran = run(set.path(), &args);
        assert_eq!(ran.exit, 0, "{}", ran.err);
        assert!(ran.out.contains(found) && ran.out.contains("1 comment\n"));
    }
    let none = ["comments", "list", "sample", "--type", "SSP"];
    assert_eq!(run(set.path(), &none).out, "0 comments\n");
    for name in ["Nobody", "", ".", "..", "Cobalt/..", "/"] {
        let wrong = ["comments", "list", "sample", "--csp", name];
        assert_eq!(run(set.path(), &wrong).exit, 5, "{name}");
    }
    assert_eq!(run(set.path(), &["comments", "list", "nope"]).exit, 5);

    let (exit, value) = run_json(set.path(), &["library", "verify", "sample"]);
    let report = &value["data"]["libraries"][0];
    assert_eq!(exit, 0, "{value}");
    assert_eq!(
        (&report["sidecars"], &report["orphanedComments"]),
        (&json!(1), &json!(1))
    );

    // A damaged file is an error, not "no comments".
    let sidecar = folder.path().join("Cobalt/POAM/.foliolight-comments.yaml");
    std::fs::write(sidecar, "comments: [").unwrap();
    let (exit, value) = run_json(set.path(), &["comments", "list", "sample"]);
    assert_eq!(
        (exit, &value["errors"][0]["code"]),
        (1, &json!("COMMENTS_UNREAD"))
    );
    let (exit, value) = run_json(set.path(), &["library", "verify", "sample"]);
    assert_eq!(
        (exit, &value["errors"][0]["code"]),
        (3, &json!("LIB_COMMENTS_UNREAD"))
    );
}

#[test]
fn exported_comments_are_safe_to_open_and_replace_nothing() {
    let (folder, set) = commented();
    let out = folder.path().join("out.csv");
    let shown = out.to_str().unwrap();
    let args = [
        "comments", "export", "sample", "--format", "csv", "--out", shown,
    ];
    let ran = run(set.path(), &args);
    assert_eq!(ran.exit, 0, "{}", ran.err);
    assert!(ran.out.starts_with("Exported 2 comments to "));
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("'=1+1") && !text.contains("Kept words"));
    assert_eq!(run(set.path(), &args).exit, 7);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), text);

    // A policy that turns exporting off holds here too.
    let policy = set.path().join("shared/Foliolight");
    std::fs::create_dir_all(&policy).unwrap();
    let text = "apiVersion: foliolight/policy/v1\nlocked: {export.enabled: false}\n";
    std::fs::write(policy.join("foliolight-policy.yaml"), text).unwrap();
    std::fs::remove_file(&out).unwrap();
    assert_eq!(run_with_policy(set.path(), &args), Some(6));
    assert!(!out.exists());

    let other = folder.path().join("out.md");
    let args = [
        "comments",
        "export",
        "sample",
        "--format",
        "md",
        "--excerpts",
        "--out",
        other.to_str().unwrap(),
    ];
    assert_eq!(run(set.path(), &args).exit, 0);
    assert!(
        std::fs::read_to_string(&other)
            .unwrap()
            .contains("Kept words")
    );
}

/// Run and expect success. Gives the text a person sees.
fn good(set: &Path, args: &[&str]) -> String {
    let ran = run(set, args);
    assert_eq!(ran.exit, 0, "{args:?}: {}", ran.err);
    ran.out
}

#[test]
fn a_library_is_added_set_up_and_removed_again() {
    let folder = tempfile::tempdir().unwrap();
    let set = folder.path().join("settings");
    let root = folder.path().join("Agency packages");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&set).unwrap();
    let path = root.to_str().unwrap();

    let added = good(
        &set,
        &[
            "library",
            "add",
            path,
            "--id",
            "main",
            "--name",
            "Ours: \"A\"",
        ],
    );
    assert!(added.starts_with("Registered library \"Ours: \"A\"\" (main) at "));
    // Nothing is written to the folder, and running it again is no mistake.
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    assert!(good(&set, &["library", "add", path]).contains("Already registered"));
    for (args, exit) in [
        (vec!["library", "add", path, "--id", "other"], 1),
        (vec!["library", "add", "no-such-folder"], 5),
        (
            vec!["library", "add", set.to_str().unwrap(), "--id", "main"],
            1,
        ),
        (
            vec!["library", "add", set.to_str().unwrap(), "--id", "A/b"],
            2,
        ),
        (vec!["library", "init", "nope"], 5),
    ] {
        assert_eq!(run(&set, &args).exit, exit, "{args:?}");
    }

    let rules = root.join("foliolight-library.yaml");
    good(&set, &["library", "init", "main"]);
    let first = std::fs::read_to_string(&rules).unwrap();
    assert!(first.contains(r#"name: "Ours: \"A\"""#), "{first}");
    // The rules can be read: no warning about them.
    let (exit, value) = run_json(&set, &["library", "verify", "main"]);
    assert_eq!((exit, &value["warnings"]), (0, &json!([])));
    assert_eq!(run(&set, &["library", "init", "main"]).exit, 7);
    for (text, copy) in [("mine: 1\n", ".bak"), ("mine: 2\n", ".bak2")] {
        std::fs::write(&rules, text).unwrap();
        good(&set, &["library", "init", "main", "--force"]);
        assert_eq!(std::fs::read_to_string(&rules).unwrap(), first);
        let kept = root.join(format!("foliolight-library.yaml{copy}"));
        assert_eq!(std::fs::read_to_string(kept).unwrap(), text);
    }

    std::fs::write(
        set.join("pins.yaml"),
        "apiVersion: foliolight/pins/v1\npins: {main/a.json: current, other/a.json: current}\n",
    )
    .unwrap();
    good(&set, &["library", "remove", "main"]);
    assert!(rules.is_file());
    let pins = std::fs::read_to_string(set.join("pins.yaml")).unwrap();
    assert!(!pins.contains("main/") && pins.contains("other/"), "{pins}");
    assert_eq!(run(&set, &["library", "remove", "main"]).exit, 5);
}

#[test]
fn a_new_system_gets_its_folders_and_nothing_is_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let set = settings(folder.path());
    let made = |args: &[&str]| {
        let all = [&["csp", "scaffold", "sample"], args].concat();
        run_json(set.path(), &all)
    };
    let (exit, value) = made(&["Delta Example"]);
    assert_eq!(exit, 0, "{value}");
    assert_eq!(value["data"]["created"].as_array().unwrap().len(), 5);
    assert!(folder.path().join("Delta Example/POAM").is_dir());

    // One that is there under another name is not made a second time.
    let old = folder.path().join("Echo/System Security Plan");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("a.json"), "{}").unwrap();
    let (exit, value) = made(&["Echo", "--types", "ssp,SAR"]);
    assert_eq!(exit, 0, "{value}");
    assert_eq!(value["data"]["created"], json!(["Echo/SAR"]));
    assert_eq!(
        value["data"]["existed"],
        json!(["Echo", "Echo/System Security Plan"])
    );
    assert!(old.join("a.json").is_file());

    for name in ["..", "../out", "a/b", "", "CON", ".hidden", "x:y", "end."] {
        assert_eq!(made(&[name]).0, 2, "{name}");
    }
    assert_eq!(made(&["Foxtrot", "--types", "SSP,Nope"]).0, 2);
    assert!(!folder.path().join("Foxtrot").exists());
    let listed = good(set.path(), &["csp", "list", "sample"]);
    assert_eq!(listed, "Delta Example\nEcho\n");
}

#[test]
#[cfg(unix)]
fn folders_are_not_made_through_a_link() {
    let folder = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), folder.path().join("Delta")).unwrap();
    let set = settings(folder.path());
    let args = ["csp", "scaffold", "sample", "Delta"];
    assert_eq!(run(set.path(), &args).exit, 7);
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn settings_are_read_and_changed() {
    let set = settings(&library());
    let set = set.path();
    assert!(good(set, &["config", "path"]).ends_with("config.yaml\n"));
    assert_eq!(good(set, &["config", "get", "ui.theme"]), "system\n");
    good(set, &["config", "set", "ui.theme", "dark"]);
    good(set, &["config", "set", "ui.textScale", "120"]);
    good(set, &["config", "set", "comments.author", "007"]);
    good(
        set,
        &[
            "config",
            "set",
            "bundledPacks.foliolight/fedramp-json.enabled",
            "false",
        ],
    );
    let (_, value) = run_json(set, &["config", "get", "ui"]);
    assert_eq!(value["data"]["value"]["textScale"], 120);
    assert_eq!(good(set, &["config", "get", "comments.author"]), "007\n");
    // What was there before is still there.
    assert!(good(set, &["library", "list"]).contains("sample"));
    for (args, exit) in [
        (vec!["get", "ui.nope"], 5),
        (vec!["set", "ui.nope", "1"], 5),
        (vec!["set", "ui.textScale", "7"], 2),
        (vec!["set", "ui.theme", "pink"], 2),
        (vec!["set", "ui", "{}"], 2),
        (vec!["set", "libraries", "[]"], 2),
    ] {
        let args = [vec!["config"], args].concat();
        assert_eq!(run(set, &args).exit, exit, "{args:?}");
    }
    good(set, &["config", "validate"]);

    // A mistake is never saved over, except by a good value for it.
    let file = set.join("config.yaml");
    let wrong = "ui: {theme: pink}\ncomments: {author: Me}\n";
    std::fs::write(&file, wrong).unwrap();
    assert_eq!(run(set, &["config", "validate"]).exit, 3);
    assert_eq!(run(set, &["config", "set", "ui.textScale", "110"]).exit, 3);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), wrong);
    good(set, &["config", "set", "ui.theme", "light"]);
    good(set, &["config", "validate"]);
    assert_eq!(good(set, &["config", "get", "comments.author"]), "Me\n");

    let policy = set.join("shared/Foliolight");
    std::fs::create_dir_all(&policy).unwrap();
    let text = "apiVersion: foliolight/policy/v1\nlocked: {ui.theme: dark, libraries: []}\n";
    std::fs::write(policy.join("foliolight-policy.yaml"), text).unwrap();
    let theme = ["config", "set", "ui.theme", "light"];
    assert_eq!(run_with_policy(set, &theme), Some(6));
    let add = ["library", "add", policy.to_str().unwrap()];
    assert_eq!(run_with_policy(set, &add), Some(6));
}

#[test]
fn doctor_says_where_things_are() {
    let set = settings(&library());
    let (exit, value) = run_json(set.path(), &["doctor"]);
    let data = &value["data"];
    assert_eq!((exit, &data["network"]), (0, &json!(false)), "{value}");
    assert_eq!(data["policyFile"], Value::Null);
    if cfg!(not(windows)) {
        assert_eq!(data["webview2"], Value::Null);
    }
    let text = good(set.path(), &["doctor"]);
    assert!(text.contains("Network:   not used"), "{text}");
    assert_eq!(text.contains("WebView2"), cfg!(windows));
}

#[test]
fn views_are_listed_and_printed() {
    let set = settings(&library());
    let listed = good(set.path(), &["schema", "list"]);
    assert!(listed.contains("builtin:oscal/ssp"), "{listed}");
    let shown = good(set.path(), &["schema", "show", "builtin:oscal/ssp"]);
    // What is printed is a view file that can be used.
    let file = set.path().join("copy.view.yaml");
    std::fs::write(&file, shown).unwrap();
    good(set.path(), &["schema", "validate", file.to_str().unwrap()]);
    assert_eq!(run(set.path(), &["schema", "show", "no/view"]).exit, 5);
}

#[test]
fn a_newer_version_is_not_looked_for_while_that_is_off() {
    let folder = tempfile::tempdir().unwrap();
    let (exit, value) = run_json(folder.path(), &["update", "check"]);
    assert_eq!(exit, 6, "{value}");
    assert_eq!(value["errors"][0]["code"], "UPDATES_OFF");
    // An answer, or a failure to get one, would have been kept.
    assert!(!folder.path().join("updates.json").exists());
}

#[test]
fn a_release_counts_only_with_its_signature() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    let zip = at("foliolight-1.2.0-windows-x64.zip");
    std::fs::write(&zip, "hello\n").unwrap();
    let sums = format!("{HELLO}  foliolight-1.2.0-windows-x64.zip\n");
    std::fs::write(at("SHA256SUMS"), &sums).unwrap();
    // Throwaway keys, made for this test and gone after it.
    let sign = |name: &str| {
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .unwrap();
        let signed = minisign::sign(None, &pair.sk, sums.as_bytes(), None, None).unwrap();
        std::fs::write(at(name), pair.pk.to_box().unwrap().to_string()).unwrap();
        signed.to_string()
    };
    let signature = sign("release.pub");
    sign("other.pub");
    std::fs::write(at("SHA256SUMS.minisig"), &signature).unwrap();
    let zip = zip.to_str().unwrap();
    let check = |key: Option<&str>| {
        let path = key.map(at);
        let mut args = vec!["update", "verify", zip];
        if let Some(path) = &path {
            args.extend(["--key", path.to_str().unwrap()]);
        }
        run_json(folder.path(), &args)
    };
    let code = |value: &Value| value["errors"][0]["code"].as_str().map(str::to_owned);

    let (exit, value) = check(Some("release.pub"));
    assert_eq!(
        (exit, &value["data"]["signed"]),
        (0, &json!(true)),
        "{value}"
    );
    assert_eq!(value["data"]["version"], "1.2.0");
    // Without a key it never says that all is well.
    let (exit, value) = check(None);
    assert_eq!((exit, code(&value).as_deref()), (4, Some("NO_RELEASE_KEY")));
    let (exit, value) = check(Some("other.pub"));
    assert_eq!((exit, code(&value).as_deref()), (4, Some("BAD_SIGNATURE")));

    // A list that was changed after it was signed.
    std::fs::write(at("SHA256SUMS"), sums.clone() + "\n").unwrap();
    assert_eq!(
        code(&check(Some("release.pub")).1).as_deref(),
        Some("BAD_SIGNATURE")
    );
    std::fs::write(at("SHA256SUMS"), sums.clone() + &sums).unwrap();
    assert_eq!(check(Some("release.pub")).0, 5);
    std::fs::write(at("SHA256SUMS"), &sums).unwrap();
    std::fs::write(zip, "changed").unwrap();
    assert_eq!(
        code(&check(Some("release.pub")).1).as_deref(),
        Some("HASH_MISMATCH")
    );
}

#[test]
fn records_are_exported_as_the_app_does() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("library");
    let source = root.join("Example/VDR/report.json");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/formats/vulnerability-detail-report/valid.json");
    std::fs::copy(&sample, &source).unwrap();
    let set = settings(&root);
    let at = |name: &str| folder.path().join(name).to_str().unwrap().to_owned();
    let export = |file: &Path, out: &str, more: &[&str]| {
        let first = ["export", file.to_str().unwrap(), "--out", out];
        let format = if out.ends_with("xlsx") { "xlsx" } else { "csv" };
        let args = [&first[..], &["--format", format], more].concat();
        run_json(set.path(), &args)
    };

    // What can be exported is said when it is asked for wrongly.
    let (exit, value) = export(&source, &at("a.csv"), &["--dataset", "nope"]);
    assert_eq!(exit, 5, "{value}");
    let message = value["errors"][0]["message"].as_str().unwrap();
    let dataset = message.rsplit("It has ").next().unwrap();
    let dataset = dataset.split(", ").next().unwrap().to_owned();
    let of = ["--dataset", dataset.as_str()];

    let (exit, value) = export(&source, &at("a.csv"), &of);
    assert_eq!(exit, 0, "{value}");
    let rows = value["data"]["rows"].as_u64().unwrap();
    assert!(rows > 1);
    let about = std::fs::read_to_string(at("a.about.txt")).unwrap();
    assert!(
        about.contains("System: Example") && about.contains("Filters: None"),
        "{about}"
    );
    let first = std::fs::read(at("a.csv")).unwrap();

    // The file on its own gives the same rows, and no system.
    let (exit, _) = export(&sample, &at("b.csv"), &of);
    assert_eq!(exit, 0);
    assert_eq!(std::fs::read(at("b.csv")).unwrap(), first);
    let about = std::fs::read_to_string(at("b.about.txt")).unwrap();
    assert!(!about.contains("System:"), "{about}");
    let (exit, _) = export(
        &source,
        &at("c.xlsx"),
        &[&of[..], &["--columns", "all"]].concat(),
    );
    assert_eq!(exit, 0);
    assert!(!folder.path().join("c.about.txt").exists());

    // Nothing is replaced unless asked, and never in a library.
    assert_eq!(export(&source, &at("a.csv"), &of).0, 7);
    assert_eq!(
        export(&source, &at("a.csv"), &[&of[..], &["--force"]].concat()).0,
        0
    );
    let inside = at("library/Example/VDR/new.csv");
    let (exit, value) = export(&source, &inside, &of);
    assert_eq!(
        (exit, &value["errors"][0]["code"]),
        (7, &json!("INSIDE_LIBRARY"))
    );
    let agreed = [&of[..], &["--yes", "--no-about"]].concat();
    assert_eq!(export(&source, &inside, &agreed).0, 0);
    assert_eq!(
        export(&source, &inside, &[&agreed[..], &["--force"]].concat()).0,
        7
    );
    let own = source.to_str().unwrap();
    assert_eq!(export(&source, own, &[&of[..], &["--force"]].concat()).0, 7);
    assert_eq!(export(&source, &at("no/a.csv"), &of).0, 7);
    assert_eq!(
        std::fs::read(&source).unwrap(),
        std::fs::read(&sample).unwrap()
    );

    for (more, exit) in [
        (["--view", "no/view"], 5),
        (["--filter", "nope=1"], 2),
        (["--filter", "nope"], 2),
        (["--sort", "nope"], 2),
    ] {
        let (found, value) = export(&source, &at("d.csv"), &[&of[..], &more].concat());
        assert_eq!(found, exit, "{more:?}: {value}");
        assert!(!folder.path().join("d.csv").exists());
    }

    // Filters: a value again adds to it, and none of them leaves nothing.
    let (_, value) = export(
        &source,
        &at("e.csv"),
        &[&of[..], &["--sort", "nope"]].concat(),
    );
    let message = value["errors"][0]["message"].as_str().unwrap();
    let field = message.rsplit("There are ").next().unwrap();
    let field = field.split(", ").next().unwrap();
    let none = format!("{field}=no such value");
    let empty = format!("{field}=");
    let count = |name: &str, filters: &[&str]| {
        let more: Vec<_> = filters.iter().flat_map(|f| ["--filter", *f]).collect();
        let (exit, value) = export(&source, &at(name), &[&of[..], &more].concat());
        assert_eq!(exit, 0, "{value}");
        value["data"]["rows"].as_u64().unwrap()
    };
    assert_eq!(count("f.csv", &[&none]), 0);
    let first = std::fs::read_to_string(at("a.csv")).unwrap();
    assert!(first.lines().count() as u64 > rows);
    assert_eq!(count("g.csv", &[&none, &empty]), count("h.csv", &[&empty]));
    let about = std::fs::read_to_string(at("g.about.txt")).unwrap();
    assert!(about.contains("no such value or Not stated"), "{about}");
    let down = format!("{field}:desc");
    let sorted = [&of[..], &["--sort", &down, "--raw"]].concat();
    assert_eq!(export(&source, &at("i.csv"), &sorted).0, 0);
    let about = std::fs::read_to_string(at("i.about.txt")).unwrap();
    assert!(
        about.contains("last to first") && about.contains("As in the file"),
        "{about}"
    );

    std::fs::write(set.path().join("config.yaml"), "export: {enabled: false}\n").unwrap();
    assert_eq!(export(&source, &at("z.csv"), &of).0, 6);
}

#[test]
fn a_csv_file_without_a_view_exports_its_plain_table() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("list.csv");
    std::fs::write(&file, "Finding ID,open_now\nA-1,No\nA-2,=1+1\n").unwrap();
    let file = file.to_str().unwrap();
    let set = settings(folder.path());
    let detected = run(set.path(), &["detect", file]).out;
    assert!(
        detected.contains("none; a plain table would be shown"),
        "{detected}"
    );
    let elsewhere = tempfile::tempdir().unwrap();
    let out = elsewhere.path().join("out.csv");
    let to = out.to_str().unwrap();
    let args = [
        "export",
        file,
        "--dataset",
        "rows",
        "--format",
        "csv",
        "--out",
        to,
    ];
    let (exit, value) = run_json(set.path(), &args);
    assert_eq!((exit, &value["data"]["rows"]), (0, &json!(2)), "{value}");
    let written = std::fs::read_to_string(out).unwrap();
    assert!(
        written.contains("Finding ID,open_now\r\nA-1,No\r\n"),
        "{written}"
    );
    assert!(!written.contains(",=1+1"), "{written}");
}

#[test]
fn types_from_the_library_cannot_name_other_places() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("library");
    std::fs::create_dir(&root).unwrap();
    let set = settings(&root);
    for bad in [
        "CON",
        "bad.",
        ".hidden",
        "../out",
        r"..\..\out",
        r"C:\out",
        "a:b",
    ] {
        let rules = json!({"apiVersion": "foliolight/library/v1", "kind": "Library",
            "documentTypes": [{"type": bad, "match": {"names": ["x"]}}]});
        std::fs::write(root.join("foliolight-library.yaml"), rules.to_string()).unwrap();
        let types = format!("SSP,{bad}");
        let args = ["csp", "scaffold", "sample", "Delta", "--types", &types];
        assert_eq!(run(set.path(), &args).exit, 3, "{bad}");
        // Everything is checked before anything is made.
        assert!(!root.join("Delta").exists(), "{bad}");
    }
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
#[cfg(unix)]
fn folders_are_not_made_through_a_link_that_the_library_follows() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("Real")).unwrap();
    std::os::unix::fs::symlink("Real", folder.path().join("Delta")).unwrap();
    let set = settings(folder.path());
    let config = set.path().join("config.yaml");
    let mut text = std::fs::read_to_string(&config).unwrap();
    text.push_str("    followLinks: within-root\n");
    std::fs::write(&config, text).unwrap();
    let args = ["csp", "scaffold", "sample", "Delta"];
    assert_eq!(run(set.path(), &args).exit, 7);
    let made = std::fs::read_dir(folder.path().join("Real")).unwrap();
    assert_eq!(made.count(), 0);
}

#[test]
fn policy_is_the_first_reason_given() {
    let set = tempfile::tempdir().unwrap();
    let policy = set.path().join("shared/Foliolight");
    std::fs::create_dir_all(&policy).unwrap();
    let text = json!({"apiVersion": "foliolight/policy/v1", "locked": {"export.enabled": false, "libraries": []}});
    std::fs::write(policy.join("foliolight-policy.yaml"), text.to_string()).unwrap();
    let known = library();
    let known = known.to_str().unwrap();
    for args in [
        &["library", "add", known][..],
        &["library", "add", "/no/such/folder"],
        &["library", "remove", "nope"],
        &[
            "export",
            "/no/such",
            "--dataset",
            "a",
            "--format",
            "csv",
            "--out",
            "/no/such/a",
        ],
    ] {
        assert_eq!(run_with_policy(set.path(), args), Some(6), "{args:?}");
    }
}

#[test]
fn an_export_is_in_the_order_of_its_table() {
    let folder = tempfile::tempdir().unwrap();
    let control = |id: &str, title: &str| json!({"id": id, "title": title, "class": "SP800-53"});
    let controls = [
        control("zz-1", "Alpha"),
        control("ac-1", "Zeta"),
        control("zz-2", "Middle"),
    ];
    let text = json!({"catalog": {
        "uuid": "3f2b8b4e-1f0a-4c53-9d53-0d6f0f7f4b11",
        "metadata": {"title": "Example", "last-modified": "2026-10-01T00:00:00Z",
            "version": "1", "oscal-version": "1.1.3"},
        "groups": [{"id": "g", "title": "All", "controls": controls}]}});
    let file = folder.path().join("catalog.json");
    std::fs::write(&file, text.to_string()).unwrap();
    let set = tempfile::tempdir().unwrap();
    let out = folder.path().join("out");
    let export = |more: &[&str]| {
        let args = [
            "export",
            file.to_str().unwrap(),
            "--dataset",
            "controls",
            "--format",
            "csv",
            "--out",
            out.to_str().unwrap(),
        ];
        run_json(set.path(), &[&args[..], more].concat())
    };
    let (exit, value) = export(&["--sort", "title"]);
    assert_eq!(exit, 0, "{value}");
    let written = std::fs::read_to_string(folder.path().join("out.csv")).unwrap();
    let place = |id: &str| written.to_lowercase().find(id).unwrap();
    assert!(
        place("ac-1") < place("zz-1") && place("zz-1") < place("zz-2"),
        "{written}"
    );
    let about = std::fs::read_to_string(folder.path().join("out.about.txt")).unwrap();
    assert!(
        about.contains("Family, first to last; then Title, first to last"),
        "{about}"
    );

    // The ending was added, and the file is found again with it.
    assert_eq!(export(&[]).0, 7);
    assert_eq!(export(&["--force"]).0, 0);
    // A folder is not a file without an ending.
    std::fs::create_dir(&out).unwrap();
    assert_eq!(export(&["--force"]).0, 7);
}

#[test]
fn a_file_that_opens_slowly_is_waited_for() {
    let folder = tempfile::tempdir().unwrap();
    let mut text = String::from("ID,Title,Note\n");
    for i in 0..400_000 {
        text += &format!("A-{i},Example,\"A longer text, with a comma\"\n");
    }
    let file = folder.path().join("list.csv");
    std::fs::write(&file, text).unwrap();
    let out = folder.path().join("out.csv");
    let set = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    let file = {
        // Through a link, which was named here and so was meant.
        let link = folder.path().join("latest.csv");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        link
    };
    let args = [
        "export",
        file.to_str().unwrap(),
        "--dataset",
        "rows",
        "--format",
        "csv",
        "--out",
        out.to_str().unwrap(),
    ];
    let (exit, value) = run_json(set.path(), &args);
    assert_eq!(
        (exit, &value["data"]["rows"]),
        (0, &json!(400_000)),
        "{value}"
    );
}

#[test]
fn settings_that_mean_nothing_are_refused() {
    let set = tempfile::tempdir().unwrap();
    for (args, exit) in [
        (&["config", "get", "bundledPacks..enabled"][..], 5),
        (&["config", "set", "bundledPacks..enabled", "false"], 5),
        (&["config", "set", "export.startFolder", "banana"], 2),
        (&["config", "set", "export.startFolder", "last-used"], 0),
    ] {
        assert_eq!(run(set.path(), args).exit, exit, "{args:?}");
    }
}

#[test]
fn a_view_of_ones_own_is_the_one_that_is_shown() {
    let set = tempfile::tempdir().unwrap();
    let id = "builtin:oscal/catalog";
    let shown = |set: &Path| run_json(set, &["schema", "show", id]).1["data"].clone();
    let mut view = shown(set.path())["view"].clone();
    view["metadata"]["version"] = json!("9.9.9");
    std::fs::create_dir(set.path().join("views")).unwrap();
    let file = set.path().join("views/own.view.yaml");
    std::fs::write(&file, view.to_string()).unwrap();
    let found = shown(set.path());
    assert_eq!(found["view"]["metadata"]["version"], "9.9.9");
    assert_eq!(found["pack"], Value::Null);
    // One with mistakes is not used, so it is not shown either.
    view["sections"] = json!("nothing");
    view["pages"] = json!(3);
    std::fs::write(&file, view.to_string()).unwrap();
    assert_ne!(shown(set.path())["view"]["metadata"]["version"], "9.9.9");
}
