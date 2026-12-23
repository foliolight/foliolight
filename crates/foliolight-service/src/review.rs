// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Review files: check the files of a new system against the known formats,
//! so the user can confirm their views once.
//!
//! A unit is what can be new: the files directly in a system folder, or one of
//! the folders below it. Units already reviewed are listed in the settings.

use crate::libraries::{self, Place};
use crate::viewing::{describe_findings, suit};
use crate::{Answer, Failure, Service};
use foliolight_core::config::{Binding, BindingMatch, Config};
use foliolight_core::document::Document;
use foliolight_core::library::{self, Entry, EntryKind};
use foliolight_core::pack::Shelf;
use foliolight_core::parsers::node::Flow;
use foliolight_core::{Limits, ReadError, Reason as ReadReason};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Most files one review reads. Later ones are checked when they are opened.
const MAX_FILES: usize = 2000;
/// Most systems, and folders that only hold systems, looked into.
const MAX_SYSTEMS: usize = 1000;
/// Most folders looked into below one folder of a system.
const MAX_FOLDERS: usize = 2000;
/// Names sent to the window for one row.
const SHOWN_NAMES: usize = 3;

struct Unit {
    /// The system folder, or a folder directly inside it.
    path: String,
    system: String,
    system_name: String,
    /// Empty for the files directly in the system folder.
    folder: String,
}

/// The system folders of a library.
fn systems(place: &Place) -> Vec<Entry> {
    let mut found = Vec::new();
    let mut waiting = vec![String::new()];
    let mut looked = 0;
    while let Some(folder) = waiting.pop() {
        looked += 1;
        if looked > MAX_SYSTEMS {
            break;
        }
        let Ok(listing) = library::list(&place.root, &folder, &place.rules, &mut || Flow::Continue)
        else {
            continue;
        };
        for entry in listing.entries {
            match entry.kind {
                EntryKind::System => found.push(entry),
                EntryKind::Folder => waiting.push(entry.path),
                _ => {}
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.truncate(MAX_SYSTEMS);
    found
}

/// The documents of a unit, until `each` says stop. Only names are read.
fn documents(
    place: &Place,
    unit: &Unit,
    cancelled: &AtomicBool,
    each: &mut dyn FnMut(Entry) -> Flow,
) {
    let mut waiting = vec![unit.path.clone()];
    let mut looked = 0;
    while let Some(folder) = waiting.pop() {
        looked += 1;
        if looked > MAX_FOLDERS || cancelled.load(Relaxed) {
            return;
        }
        let Ok(listing) = library::list(&place.root, &folder, &place.rules, &mut || Flow::Continue)
        else {
            continue;
        };
        for entry in listing.entries {
            match entry.kind {
                EntryKind::Document => {
                    if each(entry) == Flow::Stop {
                        return;
                    }
                }
                // The files directly in a system are one unit, and each folder
                // below it is another.
                EntryKind::Folder if !unit.folder.is_empty() => waiting.push(entry.path),
                _ => {}
            }
        }
    }
}

/// Units not reviewed yet that hold a document without a chosen view.
fn new_units(
    place: &Place,
    config: &Config,
    reviewed: &[String],
    cancelled: &AtomicBool,
) -> Vec<Unit> {
    let mut found = Vec::new();
    for system in systems(place) {
        if cancelled.load(Relaxed) {
            break;
        }
        let unit = |path: String, folder: String| Unit {
            path,
            system: system.path.clone(),
            system_name: system.display_name.clone(),
            folder,
        };
        let mut units = vec![unit(system.path.clone(), String::new())];
        let Ok(listing) = library::list(&place.root, &system.path, &place.rules, &mut || {
            Flow::Continue
        }) else {
            continue;
        };
        let folders = listing.entries.into_iter();
        let folders = folders.filter(|e| e.kind == EntryKind::Folder);
        units.extend(folders.map(|e| unit(e.path, e.name)));
        for unit in units {
            if reviewed.contains(&unit.path) {
                continue;
            }
            let mut open = false;
            documents(place, &unit, cancelled, &mut |entry| {
                open = libraries::binding(config, place, &entry.path).is_none();
                if open { Flow::Stop } else { Flow::Continue }
            });
            if open {
                found.push(unit);
            }
        }
    }
    found
}

/// What the window says about systems with files to review.
fn pending(place: &Place, config: &Config, reviewed: &[String]) -> Value {
    let mut by_system: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for unit in new_units(place, config, reviewed, &AtomicBool::new(false)) {
        let entry = by_system.entry(unit.system).or_default();
        entry.0 = unit.system_name;
        entry.1.push(unit.folder);
    }
    let systems = by_system.into_iter().map(|(path, (name, folders))| {
        let below = format!("{path}/");
        let known = reviewed.iter().any(|r| *r == path || r.starts_with(&below));
        json!({"path": path, "name": name, "folders": folders, "newSystem": !known})
    });
    json!({"systems": systems.collect::<Vec<_>>()})
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Matches,
    LooksLike,
    NotRecognized,
    Skipped,
}

/// Why a file got its status, when the differences do not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Reason {
    /// A view's own rules fit, but there is no published format to compare.
    RulesOnly,
    Unreadable,
    TooLarge,
    CloudOnly,
}

struct Checked {
    status: Status,
    reason: Option<Reason>,
    /// Views that fit, best first.
    views: Vec<String>,
    /// How the file compares with the known formats.
    recognition: Value,
}

impl Checked {
    fn without(status: Status, reason: Option<Reason>) -> Self {
        Self {
            status,
            reason,
            views: Vec::new(),
            recognition: Value::Null,
        }
    }
}

/// `None` when the review was cancelled while the file was being read.
fn check(
    place: &Place,
    shelf: &Shelf,
    limits: &Limits,
    entry: &Entry,
    cancelled: &AtomicBool,
) -> Option<Checked> {
    if entry.cloud_only {
        return Some(Checked::without(Status::Skipped, Some(Reason::CloudOnly)));
    }
    if entry.size > limits.max_file_bytes {
        return Some(Checked::without(Status::Skipped, Some(Reason::TooLarge)));
    }
    let unreadable = || Checked::without(Status::NotRecognized, Some(Reason::Unreadable));
    let mut go_on = |_| {
        if cancelled.load(Relaxed) {
            Flow::Stop
        } else {
            Flow::Continue
        }
    };
    let Ok(path) = place.resolve(&entry.path) else {
        return Some(unreadable());
    };
    // It may have been sent to the cloud since it was listed.
    if std::fs::metadata(&path).is_ok_and(|m| library::is_cloud_only(&m)) {
        return Some(Checked::without(Status::Skipped, Some(Reason::CloudOnly)));
    }
    let failed = |e: ReadError| {
        if e.reason == ReadReason::TooLarge {
            Checked::without(Status::Skipped, Some(Reason::TooLarge))
        } else {
            unreadable()
        }
    };
    let document = match Document::open(&path, limits, &mut go_on) {
        Ok(Some(document)) => document,
        Ok(None) => return None,
        Err(e) => return Some(failed(e)),
    };
    match document.build_index(&mut go_on) {
        Ok(true) => {}
        Ok(false) => return None,
        Err(e) => return Some(failed(e)),
    }
    let (_, inside) = place.split(&entry.path);
    let folder = inside.rsplit_once('/').map_or("", |p| p.0);
    let types: Vec<&str> = folder.split('/').filter(|n| !n.is_empty()).collect();
    let document_type = place.rules.document_type(&types);
    let Ok((findings, matching)) = suit(shelf, &document, &entry.name, document_type) else {
        return Some(unreadable());
    };
    let recognition = describe_findings(shelf, &findings);
    let views: Vec<String> = matching.iter().map(|v| v.view.id.clone()).collect();
    let (status, reason) = if views.is_empty() {
        (Status::NotRecognized, None)
    } else if recognition["result"] == "not-recognized" {
        (Status::LooksLike, Some(Reason::RulesOnly))
    } else if findings.is_match() && findings.other_version.is_none() {
        (Status::Matches, None)
    } else {
        (Status::LooksLike, None)
    };
    Some(Checked {
        status,
        reason,
        views,
        recognition,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Decided {
    Used(String),
    Skipped,
}

struct Row {
    /// Index of the unit.
    unit: usize,
    /// The folder the files are in, from the library root.
    folder: String,
    names: Vec<String>,
    /// Rows hold files that share all of this.
    key: String,
    checked: Checked,
    decided: Option<Decided>,
}

impl Row {
    fn needs_decision(&self) -> bool {
        self.decided.is_none() && self.checked.status != Status::Skipped
    }

    /// The view chosen for these files.
    fn view(&self) -> Option<&str> {
        match &self.decided {
            Some(Decided::Used(view)) => Some(view),
            Some(Decided::Skipped) | None => None,
        }
    }
}

#[derive(Default)]
struct Progress {
    running: bool,
    checked: usize,
    total: usize,
    /// Files left out because there are too many.
    left: usize,
    rows: Vec<Row>,
    units: Vec<Unit>,
    /// Files that already have a view, which a new rule must not take over.
    bound: Vec<Bound>,
    /// Units whose listed files have all been checked.
    complete: BTreeSet<usize>,
    /// Units with files left out, which no rule may cover as a whole.
    partial: BTreeSet<usize>,
}

struct Bound {
    /// The folder the file is in, from the library root.
    folder: String,
    name: String,
    view: String,
}

pub struct Job {
    id: u64,
    library: String,
    cancelled: AtomicBool,
    progress: Mutex<Progress>,
}

impl Job {
    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    fn run(&self, place: &Place, shelf: &Shelf, config: &Config, reviewed: &[String]) {
        let limits = &config.limits();
        let units = new_units(place, config, reviewed, &self.cancelled);
        let mut bound = Vec::new();
        let mut files: Vec<(usize, Entry)> = Vec::new();
        let mut left = 0;
        let mut partial = BTreeSet::new();
        for (at, unit) in units.iter().enumerate() {
            documents(place, unit, &self.cancelled, &mut |entry| {
                // A file with a chosen view needs no review.
                if let Some(binding) = libraries::binding(config, place, &entry.path) {
                    bound.push(Bound {
                        folder: entry.path.rsplit_once('/').map_or("", |p| p.0).to_owned(),
                        name: entry.name,
                        view: binding.schema.clone(),
                    });
                } else if files.len() < MAX_FILES {
                    files.push((at, entry));
                } else {
                    left += 1;
                    partial.insert(at);
                }
                if self.cancelled.load(Relaxed) {
                    Flow::Stop
                } else {
                    Flow::Continue
                }
            });
        }
        let mut unchecked = vec![0_usize; units.len()];
        {
            let mut progress = self.progress();
            progress.units = units;
            progress.bound = bound;
            progress.total = files.len();
            progress.left = left;
            progress.partial = partial;
        }
        for (unit, _) in &files {
            unchecked[*unit] += 1;
        }
        for (unit, entry) in files {
            if self.cancelled.load(Relaxed) {
                break;
            }
            let Some(checked) = check(place, shelf, limits, &entry, &self.cancelled) else {
                break;
            };
            let folder = entry.path.rsplit_once('/').map_or("", |p| p.0).to_owned();
            let recognition = &checked.recognition;
            let key = json!([
                checked.status,
                checked.reason,
                checked.views,
                recognition["formats"],
                recognition["otherVersion"],
            ])
            .to_string();
            let mut progress = self.progress();
            let same = |r: &&mut Row| r.unit == unit && r.folder == folder && r.key == key;
            match progress.rows.iter_mut().find(same) {
                Some(row) => row.names.push(entry.name),
                None => progress.rows.push(Row {
                    unit,
                    folder,
                    names: vec![entry.name],
                    key,
                    checked,
                    decided: None,
                }),
            }
            progress.checked += 1;
            unchecked[unit] -= 1;
            if unchecked[unit] == 0 {
                progress.complete.insert(unit);
            }
        }
        self.progress().running = false;
    }

    fn describe(&self, shelf: &Shelf) -> Value {
        let progress = self.progress();
        let view = |id: &str| {
            let name = shelf.get(id).map_or(id, |v| v.view.name.as_str());
            json!({"id": id, "name": name})
        };
        let rows = progress.rows.iter().enumerate().map(|(id, row)| {
            let unit = &progress.units[row.unit];
            let first = row.names.first().map_or("", String::as_str);
            json!({
                "id": id,
                "system": unit.system,
                "systemName": unit.system_name,
                // Below the system folder.
                "folder": row.folder.strip_prefix(&unit.system).unwrap_or("").trim_start_matches('/'),
                "path": format!("{}/{first}", row.folder),
                "names": row.names.iter().take(SHOWN_NAMES).collect::<Vec<_>>(),
                "count": row.names.len(),
                "status": row.checked.status,
                "reason": row.checked.reason,
                "views": row.checked.views.iter().map(|v| view(v)).collect::<Vec<_>>(),
                "recognition": row.checked.recognition,
                "decided": match &row.decided {
                    None => Value::Null,
                    Some(Decided::Used(id)) => json!({"use": view(id)}),
                    Some(Decided::Skipped) => json!({"use": null}),
                },
            })
        });
        json!({
            "job": self.id,
            "library": self.library,
            "running": progress.running,
            "cancelled": self.cancelled.load(Relaxed),
            "checked": progress.checked,
            "total": progress.total,
            "left": progress.left,
            "rows": rows.collect::<Vec<_>>(),
            "views": shelf.views.iter().map(|v| view(&v.view.id)).collect::<Vec<_>>(),
        })
    }
}

/// A name with each run of digits replaced by `*`.
fn pattern(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('*') {
            out.push('*');
        }
    }
    out
}

/// How far a choice may reach beyond the files it was made for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Just these names, as not everything there was checked.
    Names,
    /// Files named like these, which covers next month's.
    Alike,
    /// The folder, when nothing there would be shown otherwise.
    Folder,
}

/// Which file names a choice applies to: `None` for every file of the folder.
/// `others` are the names of the files that must not get this view.
fn names_for(names: &[String], others: &[&str], reach: Reach) -> Vec<Option<String>> {
    if reach == Reach::Folder && others.is_empty() {
        return vec![None];
    }
    // `*` in a rule stands for any text, so such a name cannot be written down.
    let names: Vec<&String> = names.iter().filter(|n| !n.contains('*')).collect();
    let patterns: BTreeSet<String> = names.iter().map(|n| pattern(n)).collect();
    let clash = patterns
        .iter()
        .any(|p| others.iter().any(|o| libraries::wildcard(p, o)));
    if clash || reach == Reach::Names {
        names.into_iter().cloned().map(Some).collect()
    } else {
        patterns.into_iter().map(Some).collect()
    }
}

/// The settings entries that show the files of a row with a view.
fn bindings(progress: &Progress, row: usize, view: &str, place: &Place) -> Vec<Binding> {
    let Some(this) = progress.rows.get(row) else {
        return Vec::new();
    };
    let first = format!("{}/x", this.folder);
    let (system, inside) = place.split(&first);
    let folder = inside.rsplit_once('/').map_or("", |p| p.0);
    let checked = progress.complete.contains(&this.unit) && !progress.partial.contains(&this.unit);
    // A rule for the system folder itself would look like one for every folder.
    let reach = match () {
        () if !checked => Reach::Names,
        () if folder.is_empty() => Reach::Alike,
        () => Reach::Folder,
    };
    let below = format!("{}/", this.folder);
    // A rule for the whole folder also covers the folders below it.
    let others = |whole: bool| -> Vec<&str> {
        let reached = |f: &str| f == this.folder || (whole && f.starts_with(&below));
        let rows = progress.rows.iter().enumerate();
        let rows = rows
            .filter(|(i, r)| *i != row && r.view() != Some(view) && reached(&r.folder))
            .flat_map(|(_, r)| r.names.iter().map(String::as_str));
        let bound = progress.bound.iter();
        let bound = bound
            .filter(|b| b.view != view && reached(&b.folder))
            .map(|b| b.name.as_str());
        rows.chain(bound).collect()
    };
    let reach = if reach == Reach::Folder && !others(true).is_empty() {
        Reach::Alike
    } else {
        reach
    };
    names_for(&this.names, &others(reach == Reach::Folder), reach)
        .into_iter()
        .map(|file_glob| Binding {
            matches: BindingMatch {
                library: place.id.clone(),
                csp: system.clone(),
                folder: folder.to_owned(),
                document_type: None,
                exact: file_glob.is_some(),
                file_glob,
            },
            schema: view.to_owned(),
        })
        .collect()
}

#[derive(Deserialize)]
struct InLibrary {
    library: String,
}

#[derive(Deserialize)]
struct OfJob {
    job: u64,
}

#[derive(Deserialize)]
struct Decide {
    job: u64,
    row: usize,
    /// The view to use, or nothing to skip the files.
    view: Option<String>,
}

impl Service {
    pub(crate) fn review_call(&self, command: &str, args: Value) -> Answer<Value> {
        match command {
            "reviewPending" => {
                let InLibrary { library } = crate::read(args)?;
                let place = self.place(&library)?;
                let (config, reviewed) = self.reviewed(&library)?;
                Ok(pending(&place, &config, &reviewed))
            }
            "reviewStart" => self.start_review(&crate::read::<InLibrary>(args)?.library),
            "reviewStatus" => {
                let job = self.review_job(crate::read::<OfJob>(args)?.job)?;
                Ok(job.describe(&self.shelf()))
            }
            "reviewCancel" => {
                self.review_job(crate::read::<OfJob>(args)?.job)?.cancel();
                Ok(Value::Null)
            }
            "reviewDecide" => {
                let Decide { job, row, view } = crate::read(args)?;
                let job = self.review_job(job)?;
                if let Some(view) = &view {
                    crate::viewing::find_view(&self.shelf(), view)?;
                }
                let decided = view.map_or(Decided::Skipped, Decided::Used);
                self.decide(&job, |id, _| (id == row).then(|| decided.clone()))
            }
            // Every row that matches, with its view.
            "reviewConfirm" => {
                let job = self.review_job(crate::read::<OfJob>(args)?.job)?;
                self.decide(&job, |_, r| {
                    let green = r.decided.is_none() && r.checked.status == Status::Matches;
                    let view = green.then(|| r.checked.views.first())?;
                    view.cloned().map(Decided::Used)
                })
            }
            // Leave the rest as they are, and do not ask again.
            "reviewSkip" => {
                let job = self.review_job(crate::read::<OfJob>(args)?.job)?;
                self.decide(&job, |_, r| r.needs_decision().then_some(Decided::Skipped))
            }
            _ => Err(Failure::with("unknown-command", command)),
        }
    }

    fn reviewed(&self, library: &str) -> Answer<(Config, Vec<String>)> {
        let config = self.state().settings.config.clone();
        let found = config.libraries.iter().find(|l| l.id == library);
        let reviewed = found
            .ok_or_else(|| Failure::new("no-library"))?
            .reviewed
            .clone();
        Ok((config, reviewed))
    }

    fn review_job(&self, id: u64) -> Answer<Arc<Job>> {
        let job = self.state().review.clone();
        job.filter(|j| j.id == id)
            .ok_or_else(|| Failure::new("no-review"))
    }

    /// Check the new units of a library, on a thread of its own.
    fn start_review(&self, library: &str) -> Answer<Value> {
        let place = self.place(library)?;
        let (config, reviewed) = self.reviewed(library)?;
        let job = Arc::new(Job {
            id: self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            library: library.to_owned(),
            cancelled: AtomicBool::new(false),
            progress: Mutex::new(Progress {
                running: true,
                ..Progress::default()
            }),
        });
        // One review at a time.
        if let Some(old) = self.state().review.replace(Arc::clone(&job)) {
            old.cancel();
        }
        let shelf = self.shelf();
        let worker = Arc::clone(&job);
        std::thread::Builder::new()
            .name("review".into())
            .spawn(move || worker.run(&place, &shelf, &config, &reviewed))?;
        Ok(json!({"job": job.id}))
    }

    /// Carry out decisions, save the views chosen, and note which units need
    /// no further review.
    fn decide(&self, job: &Job, choose: impl Fn(usize, &Row) -> Option<Decided>) -> Answer<Value> {
        let place = self.place(&job.library)?;
        let mut progress = job.progress();
        // Folder rules depend on every file having been checked.
        if progress.running {
            return Err(Failure::new("review-running"));
        }
        let choices: Vec<(usize, Decided)> = progress
            .rows
            .iter()
            .enumerate()
            .filter_map(|(id, row)| Some((id, choose(id, row)?)))
            .collect();
        // All of them first, so rows chosen together do not count as others.
        for (id, decided) in &choices {
            progress.rows[*id].decided = Some(decided.clone());
        }
        let mut state = self.state();
        let mut config = state.settings.config.clone();
        for (id, decided) in &choices {
            if let Decided::Used(view) = decided {
                for binding in bindings(&progress, *id, view, &place) {
                    config
                        .schema_bindings
                        .retain(|b| b.matches != binding.matches);
                    config.schema_bindings.push(binding);
                }
            }
        }
        let library = config.libraries.iter_mut().find(|l| l.id == job.library);
        let library = library.ok_or_else(|| Failure::new("no-library"))?;
        for (at, unit) in progress.units.iter().enumerate() {
            let settled = progress.complete.contains(&at)
                && !progress
                    .rows
                    .iter()
                    .any(|r| r.unit == at && r.needs_decision());
            if settled && !library.reviewed.contains(&unit.path) {
                library.reviewed.push(unit.path.clone());
            }
        }
        self.store(&mut state, config);
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_reaches_only_the_files_it_was_made_for() {
        assert_eq!(pattern("vdr-2026-10.json"), "vdr-*-*.json");
        let names = ["vdr-2026-09.json".to_owned(), "vdr-2026-10.json".to_owned()];
        assert_eq!(names_for(&names, &[], Reach::Folder), [None]);
        let pattern = Some("vdr-*-*.json".to_owned());
        assert_eq!(
            names_for(&names, &["notes.json"], Reach::Folder),
            std::slice::from_ref(&pattern)
        );
        assert_eq!(names_for(&names, &[], Reach::Alike), [pattern]);
        // The pattern would take in the other file too, so the names are used.
        assert_eq!(
            names_for(&names, &["vdr-1999-01.json"], Reach::Folder),
            names.clone().map(Some)
        );
        assert_eq!(names_for(&names, &[], Reach::Names), names.map(Some));
        let starred = ["a*.json".to_owned()];
        assert_eq!(
            names_for(&starred, &[], Reach::Names),
            [] as [Option<String>; 0]
        );
    }
}
