// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Walks a whole library and reports what a reviewer should know about it.

use crate::comments::{Wanted, of_library};
use crate::failure::Failure;
use crate::libraries::{Dates, Place, list};
use foliolight_core::comments::{Shared, State};
use foliolight_core::config::{Config, Library};
use foliolight_core::library::COMMENTS_FILE;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// Stable, for scripts.
    pub code: &'static str,
    pub message: String,
    pub path: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub csps: usize,
    pub document_types: usize,
    pub files: usize,
    pub unmapped: usize,
    /// Files with comments.
    pub sidecars: usize,
    /// Comments about something the newest version does not have.
    pub orphaned_comments: usize,
    #[serde(skip)]
    pub warnings: Vec<Finding>,
    #[serde(skip)]
    pub errors: Vec<Finding>,
}

fn finding(code: &'static str, message: impl Into<String>, path: &str) -> Finding {
    Finding {
        code,
        message: message.into(),
        path: path.to_owned(),
    }
}

fn unread(failure: &Failure, path: &str) -> Finding {
    match failure.code.as_str() {
        "folder-denied" => finding("LIB_ACCESS_DENIED", "Access to this folder is denied", path),
        "folder-too-deep" => finding(
            "LIB_TOO_DEEP",
            "Folders below this depth are not read",
            path,
        ),
        _ => finding("LIB_UNREADABLE", "This folder cannot be read", path),
    }
}

pub fn verify(library: &Library, config: &Config) -> Report {
    let place = Place::open(library);
    let mut report = Report::default();
    for problem in &place.problems {
        let at = &problem.pointer;
        report
            .warnings
            .push(finding("LIB_RULES", problem.message.clone(), at));
    }
    let dates = Dates::default();
    let pins = BTreeMap::new();
    let mut types = BTreeSet::new();
    let mut folders = vec![String::new()];
    let mut seen = HashSet::new();
    while let Some(folder) = folders.pop() {
        // Followed links can lead back to a folder already read.
        if place.rules.follow_links
            && let Ok(real) = place.resolve(&folder).map(|p| p.canonicalize())
            && real.is_ok_and(|real| !seen.insert(real))
        {
            let message = "This folder was already read under another name";
            report
                .warnings
                .push(finding("LIB_LINK_REPEATED", message, &folder));
            continue;
        }
        let listing = match list(&place, &folder, config, &pins, &dates) {
            Ok(listing) => listing,
            Err(failure) => {
                report.errors.push(unread(&failure, &folder));
                continue;
            }
        };
        let (system, inside) = place.split(&folder);
        let names: Vec<&str> = inside.split('/').filter(|n| !n.is_empty()).collect();
        let several = place.rules.conflicting_types(&names);
        if !names.is_empty() && !several.is_empty() {
            let message = format!(
                "More than one rule fits this folder: {}",
                several.join(", ")
            );
            report
                .warnings
                .push(finding("LIB_CONFLICTING_RULES", message, &folder));
        }
        if listing["more"] == true {
            let message = "This folder has more items than are read";
            report
                .warnings
                .push(finding("LIB_TOO_MANY_ENTRIES", message, &folder));
        }
        let unreadable = listing["unreadable"].as_u64().unwrap_or(0);
        if unreadable > 0 {
            let message = format!("{unreadable} items here cannot be read");
            report
                .errors
                .push(finding("LIB_UNREADABLE", message, &folder));
        }
        let mut unmapped = false;
        let mut estimated = false;
        let entries = listing["entries"].as_array().map_or(&[][..], Vec::as_slice);
        for entry in entries {
            let path = entry["path"].as_str().unwrap_or_default();
            match entry["kind"].as_str().unwrap_or_default() {
                "system" => {
                    report.csps += 1;
                    folders.push(path.to_owned());
                }
                "folder" => folders.push(path.to_owned()),
                "link" => {
                    let message = "This is a link, and links are not followed";
                    report
                        .warnings
                        .push(finding("LIB_LINK_SKIPPED", message, path));
                }
                kind => {
                    report.files += 1;
                    match entry["type"].as_str() {
                        Some(name) => {
                            types.insert((system.clone(), name.to_owned()));
                        }
                        None => unmapped |= kind == "document",
                    }
                    estimated |= entry["version"]["estimated"] == true;
                    if entry["tooLarge"] == true {
                        let message = format!(
                            "This file is over the limit of {} MB",
                            config.limits().max_file_bytes / (1024 * 1024)
                        );
                        report
                            .errors
                            .push(finding("LIB_FILE_TOO_LARGE", message, path));
                    }
                    if entry["cloudOnly"] == true {
                        let message = "This file is in the cloud, so it was not read";
                        report
                            .warnings
                            .push(finding("LIB_CLOUD_ONLY", message, path));
                    }
                }
            }
        }
        if unmapped {
            report.unmapped += 1;
            let message = "This folder is not mapped to a document type";
            report
                .warnings
                .push(finding("LIB_UNMAPPED_FOLDER", message, &folder));
        }
        if estimated {
            let message = "The order of versions here is estimated from file dates";
            report
                .warnings
                .push(finding("LIB_ORDER_ESTIMATED", message, &folder));
        }
    }
    report.document_types = types.len();
    count_comments(library, config, &mut report);
    // The order folders are read in is not the order to report them in.
    report.warnings.sort_by(|a, b| a.path.cmp(&b.path));
    report.errors.sort_by(|a, b| a.path.cmp(&b.path));
    report
}

/// Folders that cannot be read were reported already.
fn count_comments(library: &Library, config: &Config, report: &mut Report) {
    let Ok(found) = of_library(library, config, &Wanted::default()) else {
        return;
    };
    report.sidecars = found.files;
    let orphaned = |c: &&Shared| c.state == Some(State::Orphaned);
    report.orphaned_comments = found.comments.iter().filter(orphaned).count();
    for (path, failure) in found.unread {
        if path.ends_with(COMMENTS_FILE) {
            let message = match failure.code.as_str() {
                "comments-broken" => "This comments file is damaged",
                "comments-link" => "This comments file is a link, and links are not followed",
                _ => "This comments file cannot be read",
            };
            report
                .errors
                .push(finding("LIB_COMMENTS_UNREAD", message, &path));
        }
    }
}

/// Used by the command line to print a report as JSON.
pub fn data(report: &Report) -> Value {
    serde_json::to_value(report).unwrap_or_default()
}
