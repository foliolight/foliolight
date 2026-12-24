// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

use crate::Setup;
use crate::output::{Outcome, code, counted};
use crate::views;
use clap::Args;
use foliolight_core::config::{FILE, POLICY_FILE};
use foliolight_core::document::{Document, Format};
use foliolight_core::oscal;
use foliolight_core::parsers::node::Flow;
use foliolight_core::paths::{PathError, resolve};
use foliolight_service::hashes::{self, Pasted};
use foliolight_service::verify;
use serde_json::json;
use std::io;
use std::path::{Path, PathBuf};

pub fn cannot_open(outcome: &mut Outcome, path: &Path, error: &io::Error) {
    let shown = path.display().to_string();
    match error.kind() {
        io::ErrorKind::NotFound => {
            outcome.fail(
                code::NOT_FOUND,
                "NOT_FOUND",
                "There is no such file",
                &shown,
            );
        }
        io::ErrorKind::PermissionDenied => {
            outcome.fail(code::GENERAL, "ACCESS_DENIED", "Access is denied", &shown);
        }
        _ => outcome.fail(
            code::GENERAL,
            "READ_FAILED",
            "The file cannot be read",
            &shown,
        ),
    }
}

/// Open a file to read it, or say why not.
pub fn open(outcome: &mut Outcome, setup: &Setup, file: &Path) -> Option<Document> {
    let shown = file.display().to_string();
    match std::fs::metadata(file) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => {
            outcome.fail(code::USAGE, "NOT_A_FILE", "This is not a file", &shown);
            return None;
        }
        Err(error) => {
            cannot_open(outcome, file, &error);
            return None;
        }
    }
    let limits = setup.settings.config.limits();
    let found = Document::open(file, &limits, &mut |_| Flow::Continue);
    found.unwrap_or_else(|error| {
        outcome.fail(code::GENERAL, "UNREADABLE", error.to_string(), &shown);
        None
    })
}

pub fn detect(setup: &Setup, file: &Path, fit: bool) -> Outcome {
    let mut outcome = Outcome::new("detect");
    let Some(document) = open(&mut outcome, setup, file) else {
        return outcome;
    };
    let oscal = match oscal::identify(&document) {
        Ok(oscal) => oscal,
        Err(error) => {
            let shown = file.display().to_string();
            outcome.fail(code::GENERAL, "UNREADABLE", error.to_string(), &shown);
            return outcome;
        }
    };
    let format = match document.format {
        Format::Json => "JSON",
        Format::Xml => "XML",
        Format::Yaml => "YAML",
        Format::Csv => "CSV",
    };
    outcome.line(format!("Format:  {format}"));
    match &oscal {
        Some(o) => outcome.line(format!("OSCAL:   {} {}", o.title, o.version)),
        None => outcome.line("OSCAL:   no"),
    }
    outcome.data = json!({
        "format": format,
        "oscal": oscal.map(|o| json!({"model": o.model, "version": o.version})),
    });
    views::suited(&mut outcome, setup, file, &document, fit);
    outcome
}

#[derive(Args)]
pub struct Hash {
    /// Files to hash. With --sums alone, every file in the list is checked
    #[arg(required_unless_present = "sums")]
    files: Vec<PathBuf>,
    #[arg(long, value_parser = ["sha256", "sha384", "sha512"], default_value = "sha256")]
    algorithm: String,
    /// Compare one file with this hash
    #[arg(long, value_name = "HASH", conflicts_with_all = ["sums", "algorithm"])]
    expect: Option<String>,
    /// Compare files with a list in sha256sum format
    #[arg(long, value_name = "LIST", conflicts_with = "algorithm")]
    sums: Option<PathBuf>,
}

pub fn hash(args: &Hash) -> Outcome {
    let mut outcome = Outcome::new("hash");
    if let Some(expect) = &args.expect {
        expected(&mut outcome, args, expect);
    } else if let Some(list) = &args.sums {
        listed(&mut outcome, args, list);
    } else {
        let bits = args.algorithm[3..].parse().unwrap_or(256);
        let mut results = Vec::new();
        for file in &args.files {
            let shown = file.display().to_string();
            match hashes::hash(file, bits) {
                Ok(hash) => {
                    outcome.line(format!("{hash}  {shown}"));
                    results.push(json!({"file": shown, "hash": hash}));
                }
                Err(error) => cannot_open(&mut outcome, file, &error),
            }
        }
        outcome.data = json!({"algorithm": args.algorithm, "files": results});
    }
    outcome
}

fn expected(outcome: &mut Outcome, args: &Hash, expect: &str) {
    let [file] = args.files.as_slice() else {
        outcome.fail(code::USAGE, "USAGE", "--expect compares one file", "");
        return;
    };
    let (bits, hex) = match hashes::read(expect) {
        Pasted::Hash { bits, hex } => (bits, hex),
        Pasted::Weak(name) => {
            let message = format!(
                "This looks like {name}, which is too weak for this check. Ask for SHA-256"
            );
            outcome.fail(code::USAGE, "WEAK_HASH", message, "");
            return;
        }
        Pasted::NotAHash => {
            outcome.fail(
                code::USAGE,
                "NOT_A_HASH",
                "That does not look like a hash",
                "",
            );
            return;
        }
    };
    let shown = file.display().to_string();
    match hashes::hash(file, bits) {
        Ok(actual) => {
            let same = actual == hex;
            outcome.data = json!({"file": shown, "algorithm": format!("sha{bits}"), "hash": actual, "matches": same});
            if same {
                outcome.line(format!(
                    "Match: SHA-{bits} of {shown} matches the hash you supplied."
                ));
            } else {
                let message = format!("SHA-{bits} does not match the hash you supplied");
                outcome.fail(code::MISMATCH, "HASH_MISMATCH", message, &shown);
            }
        }
        Err(error) => cannot_open(outcome, file, &error),
    }
}

fn listed(outcome: &mut Outcome, args: &Hash, list: &Path) {
    let entries = match hashes::read_list(list) {
        Ok(entries) => entries,
        Err(error) => return cannot_open(outcome, list, &error),
    };
    let folder = match list.parent() {
        Some(folder) if folder != Path::new("") => folder,
        _ => Path::new("."),
    };
    let mut wanted: Vec<(PathBuf, Option<String>)> = Vec::new();
    if args.files.is_empty() {
        if entries.is_empty() {
            let shown = list.display().to_string();
            outcome.fail(
                code::INVALID,
                "EMPTY_LIST",
                "The list names no files",
                &shown,
            );
        }
        for (name, hash) in entries {
            // A list may not lead outside its own folder, by name or by link.
            let found = match resolve(folder, &name, false) {
                _ if name.is_empty() => Err(PathError::NotAllowed),
                found => found,
            };
            match found {
                Ok(path) => wanted.push((path, Some(hash))),
                Err(PathError::Missing) => {
                    let message = "The list names this file, but it is missing";
                    outcome.fail(code::NOT_FOUND, "NOT_FOUND", message, &name);
                }
                Err(_) => {
                    let message = "The list names a path that is not allowed";
                    outcome.fail(code::INVALID, "UNSAFE_PATH", message, &name);
                }
            }
        }
    } else {
        for file in &args.files {
            let name = file.file_name().map(|n| n.to_string_lossy().into_owned());
            let hash = entries
                .iter()
                .find(|(listed, _)| {
                    Some(listed.rsplit('/').next().unwrap_or("")) == name.as_deref()
                })
                .map(|(_, hash)| hash.clone());
            wanted.push((file.clone(), hash));
        }
    }
    let mut results = Vec::new();
    for (file, listed) in wanted {
        let shown = file.display().to_string();
        let Some(listed) = listed else {
            outcome.fail(
                code::NOT_FOUND,
                "NOT_LISTED",
                "The list does not name this file",
                &shown,
            );
            continue;
        };
        match hashes::hash(&file, 256) {
            Ok(actual) => {
                let same = actual.eq_ignore_ascii_case(&listed);
                results.push(json!({"file": shown, "hash": actual, "matches": same}));
                if same {
                    outcome.line(format!("Match: {shown}"));
                } else {
                    let message = "SHA-256 does not match the list";
                    outcome.fail(code::MISMATCH, "HASH_MISMATCH", message, &shown);
                }
            }
            Err(error) => cannot_open(outcome, &file, &error),
        }
    }
    outcome.data = json!({"algorithm": "sha256", "files": results});
}

pub fn list_libraries(setup: &Setup) -> Outcome {
    let mut outcome = Outcome::new("library list");
    let libraries = &setup.settings.config.libraries;
    if libraries.is_empty() {
        outcome.line("There are no libraries. Add one with library add.");
    }
    for library in libraries {
        outcome.line(format!(
            "{}  {}  {}",
            library.id,
            library.name,
            library.path.display()
        ));
    }
    outcome.data = json!({
        "libraries": libraries.iter().map(|l| json!({"id": l.id, "name": l.name, "path": l.path})).collect::<Vec<_>>(),
    });
    outcome
}

pub fn verify(setup: &Setup, id: Option<&str>) -> Outcome {
    let mut outcome = Outcome::new("library verify");
    let config = &setup.settings.config;
    let chosen: Vec<_> = config
        .libraries
        .iter()
        .filter(|l| id.is_none_or(|id| l.id == id))
        .collect();
    if chosen.is_empty() {
        let message = match id {
            Some(id) => format!("There is no library \"{id}\""),
            None => "There are no libraries to check".to_owned(),
        };
        outcome.fail(code::NOT_FOUND, "NO_LIBRARY", message, "");
        return outcome;
    }
    let mut results = Vec::new();
    for library in chosen {
        let report = verify::verify(library, config);
        outcome.line(format!(
            "{}: {} systems, {} document types, {} files, {} folders not mapped",
            library.name, report.csps, report.document_types, report.files, report.unmapped
        ));
        if report.sidecars > 0 {
            outcome.line(format!(
                "{}: {}, {} not found in the newest version",
                library.name,
                counted(report.sidecars, "comments file"),
                counted(report.orphaned_comments, "comment"),
            ));
        }
        let mut data = verify::data(&report);
        data["id"] = json!(library.id);
        results.push(data);
        if !report.errors.is_empty() && outcome.exit == code::OK {
            outcome.exit = code::INVALID;
        }
        outcome.warnings.extend(report.warnings);
        outcome.errors.extend(report.errors);
    }
    outcome.data = json!({"libraries": results});
    outcome
}

/// The newest WebView2 runtime, by the name of its folder. Per computer, then
/// for this user only.
fn webview() -> Option<String> {
    let roots = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"];
    let numbers = |name: &str| -> Option<Vec<u32>> {
        let parts = name.split('.').map(|n| n.parse().ok());
        parts.collect::<Option<Vec<_>>>().filter(|p| p.len() == 4)
    };
    roots.iter().filter_map(std::env::var_os).find_map(|root| {
        let folder = Path::new(&root).join("Microsoft/EdgeWebView/Application");
        let names = std::fs::read_dir(folder).ok()?.flatten();
        let names = names.map(|e| e.file_name().to_string_lossy().into_owned());
        let versions = names.filter_map(|n| Some((numbers(&n)?, n)));
        versions.max().map(|(_, name)| name)
    })
}

pub fn doctor(setup: &Setup) -> Outcome {
    let mut outcome = Outcome::new("doctor");
    let folders = &setup.folders;
    let settings = &setup.settings;
    let mode = if folders.portable {
        "portable"
    } else {
        "per user"
    };
    let file = folders.data.as_ref().map(|d| d.join(FILE));
    outcome.line(format!("Version:   {}", env!("CARGO_PKG_VERSION")));
    outcome.line(format!("Mode:      {mode}"));
    outcome.line(match &file {
        Some(file) => format!("Settings:  {}", file.display()),
        None => "Settings:  not saved, this folder cannot be written to".to_owned(),
    });
    if !settings.locked.is_empty() {
        outcome.line(format!(
            "Set by your organization: {}",
            settings.locked.join(", ")
        ));
    }
    for name in &settings.problems {
        outcome.warnings.push(verify::Finding {
            code: "SETTING_IGNORED",
            message: "This setting could not be used, so the default applies".into(),
            path: name.clone(),
        });
    }
    let policy = folders.policy.iter().map(|p| p.join(POLICY_FILE));
    let policy = policy.into_iter().find(|p| p.is_file());
    outcome.line(match &policy {
        Some(file) => format!("Policy:    {}", file.display()),
        None => "Policy:    none".to_owned(),
    });
    outcome.line(if settings.config.updates.check {
        "Network:   used to ask github.com for a newer version. Turn it off with updates.check"
    } else {
        "Network:   not used. Update checks are off"
    });
    let runtime = webview();
    if cfg!(windows) {
        outcome.line(match &runtime {
            Some(version) => format!("WebView2:  {version}"),
            None => "WebView2:  not found in its usual place. The app needs it".to_owned(),
        });
    }
    let mut libraries = Vec::new();
    for library in &settings.config.libraries {
        let reachable = std::fs::read_dir(&library.path).is_ok();
        let state = if reachable {
            "can be read"
        } else {
            "cannot be read"
        };
        outcome.line(format!("Library:   {} {state}", library.name));
        if !reachable {
            let shown = library.path.display().to_string();
            outcome.fail(
                code::GENERAL,
                "LIB_UNREADABLE",
                "This library cannot be read",
                &shown,
            );
        }
        libraries.push(json!({"id": library.id, "path": library.path, "readable": reachable}));
    }
    outcome.data = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "portable": folders.portable,
        "settingsFile": file,
        "locked": settings.locked,
        "policyFile": policy,
        "network": settings.config.updates.check,
        "webview2": runtime,
        "libraries": libraries,
    });
    outcome
}
