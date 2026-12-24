// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! `export`: the records of a file as CSV or XLSX. The app's own service does
//! the work, so the rules about where and what to write are the same.

use crate::Setup;
use crate::commands::cannot_open;
use crate::output::{Outcome, code, counted};
use foliolight_service::{Answer, Failure, Host, Service, inspect, plain_path};
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(clap::Args)]
pub struct Export {
    file: PathBuf,
    /// The records to export, by the id the view gives them
    #[arg(long, value_name = "ID")]
    dataset: String,
    /// The view to read the file with. The one the app would use without this
    #[arg(long, value_name = "ID")]
    view: Option<String>,
    /// Only records with this value. Nothing after = means not stated. The
    /// same field again adds a value, another field narrows further
    #[arg(long, value_name = "FIELD=VALUE")]
    filter: Vec<String>,
    /// Order by this field. Add :desc for last to first
    #[arg(long, value_name = "FIELD[:desc]")]
    sort: Option<String>,
    /// The columns of the table, or every field of the records
    #[arg(long, value_parser = ["visible", "all"], default_value = "visible")]
    columns: String,
    /// Values as the file has them, not as they are shown
    #[arg(long)]
    raw: bool,
    #[arg(long, value_parser = ["csv", "xlsx"])]
    format: String,
    #[arg(long, value_name = "FILE")]
    out: PathBuf,
    /// Do not write the text file that says where a CSV came from
    #[arg(long)]
    no_about: bool,
    /// Replace the file if it exists. Never inside a library
    #[arg(long)]
    force: bool,
    /// Save inside a library, where the file may be synced to others
    #[arg(long)]
    yes: bool,
}

/// Answers the questions of the service with what was given on the command
/// line. Nothing is ever opened or shown.
struct Given {
    file: PathBuf,
    out: PathBuf,
}

impl Host for Given {
    fn choose_folder(&self) -> Option<PathBuf> {
        None
    }
    fn choose_file(&self) -> Option<PathBuf> {
        Some(self.file.clone())
    }
    fn choose_save(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        Some(self.out.clone())
    }
    fn open(&self, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn reveal(&self, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn downloads(&self) -> Option<PathBuf> {
        None
    }
}

/// Ask until the answer is there. The service waits a little each time.
fn ask(service: &Service, command: &str, args: &Value) -> Answer<Value> {
    loop {
        let answer = service.call(command, args.clone())?;
        if answer["waiting"] != true && answer["done"] != false {
            return Ok(answer);
        }
    }
}

fn list<'v>(value: &'v Value, name: &str) -> &'v [Value] {
    value[name].as_array().map_or(&[], Vec::as_slice)
}

fn with_id<'v>(values: &'v [Value], id: &str) -> Option<&'v Value> {
    values.iter().find(|v| v["id"].as_str() == Some(id))
}

fn ids(values: &[Value]) -> String {
    let ids: Vec<_> = values.iter().filter_map(|v| v["id"].as_str()).collect();
    ids.join(", ")
}

/// Every table about these records, also those inside other sections.
fn tables<'v>(sections: &'v [Value], dataset: &str, found: &mut Vec<&'v Value>) {
    for section in sections {
        if section["layout"] == "table" && section["dataset"].as_str() == Some(dataset) {
            found.push(section);
        }
        tables(list(section, "sections"), dataset, found);
    }
}

/// Why it did not work, in the terms of the command line.
fn explain(outcome: &mut Outcome, failure: &Failure, args: &Export) {
    let file = args.file.display().to_string();
    let out = args.out.display().to_string();
    let (exit, name, message, path) = match failure.code.as_str() {
        "export-off" => (
            code::DENIED,
            "EXPORT_OFF",
            "Exporting is turned off in the settings",
            "",
        ),
        "export-source" => (
            code::NOT_WRITABLE,
            "NOT_WRITABLE",
            "This is the file being exported",
            out.as_str(),
        ),
        "export-exists" => (
            code::NOT_WRITABLE,
            "NOT_WRITABLE",
            "There is already a file with this name, or with the name of its description",
            out.as_str(),
        ),
        "export-place" | "export-denied" | "export-full" | "export-failed" => {
            let message = match failure.code.as_str() {
                "export-denied" => "Access is denied",
                "export-full" => "There is not enough free space",
                _ => "The file cannot be written here",
            };
            (code::NOT_WRITABLE, "NOT_WRITABLE", message, out.as_str())
        }
        "cloud-only" => (
            code::GENERAL,
            "CLOUD_ONLY",
            "This file is stored in the cloud and is not on this computer yet",
            file.as_str(),
        ),
        "not-a-file" => (
            code::USAGE,
            "NOT_A_FILE",
            "This is not a file",
            file.as_str(),
        ),
        _ => {
            let message = if failure.detail.is_empty() {
                &failure.code
            } else {
                &failure.detail
            };
            outcome.fail(code::GENERAL, "UNREADABLE", message, &file);
            return;
        }
    };
    outcome.fail(exit, name, message, path);
}

pub fn export(setup: &Setup, args: &Export) -> Outcome {
    let mut outcome = Outcome::new("export");
    // Policy comes before every other reason, so a script can rely on it.
    if !setup.settings.config.export.enabled {
        explain(&mut outcome, &Failure::new("export-off"), args);
        return outcome;
    }
    if let Err(error) = std::fs::metadata(&args.file) {
        cannot_open(&mut outcome, &args.file, &error);
        return outcome;
    }
    let shown = args.out.display().to_string();
    let mut out = std::path::absolute(&args.out).unwrap_or_else(|_| args.out.clone());
    if !out.parent().is_some_and(Path::is_dir) {
        let message = "There is no such folder to save in";
        outcome.fail(code::NOT_WRITABLE, "NOT_WRITABLE", message, &shown);
        return outcome;
    }
    if out.is_dir() || shown.ends_with(['/', '\\']) {
        let message = "This is a folder. Name the file to save";
        outcome.fail(code::NOT_WRITABLE, "NOT_WRITABLE", message, &shown);
        return outcome;
    }
    let has_ending = out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(&args.format));
    if !has_ending {
        let mut name = out.into_os_string();
        name.push(format!(".{}", args.format));
        out = name.into();
    }
    // Before the file is read, which can take a while. The service looks
    // again when it writes.
    if !args.force && out.symlink_metadata().is_ok() {
        let message = "There is already a file with this name. Replace it with --force";
        outcome.fail(code::NOT_WRITABLE, "NOT_WRITABLE", message, &shown);
        return outcome;
    }
    let host = Given {
        // A link that was named here is one that was meant.
        file: args
            .file
            .canonicalize()
            .map_or_else(|_| args.file.clone(), plain_path),
        out,
    };
    let service = Service::new(Arc::new(host), setup.folders.clone());
    if let Err(failure) = run(&mut outcome, setup, &service, args) {
        explain(&mut outcome, &failure, args);
    }
    outcome
}

/// Everything after the checks of the paths. Mistakes in what was asked for
/// are in the outcome, and what the service refuses is the error.
fn run(outcome: &mut Outcome, setup: &Setup, service: &Service, args: &Export) -> Answer<()> {
    // In a library the description also names the system and document type.
    let place = match inspect::in_library(&setup.settings.config, &args.file) {
        Some((library, path)) => json!({"library": library, "path": path}),
        None => service.call("chooseFile", json!({}))?,
    };
    let mut status = service.call("open", place)?;
    let session = status["session"].clone();
    while status["phase"] == "opening" {
        std::thread::sleep(Duration::from_millis(50));
        status = service.call("status", json!({"session": session}))?;
    }
    let Some(view) = choose_view(outcome, service, &session, args)? else {
        return Ok(());
    };
    let about = ask(service, "view", &json!({"session": session, "view": view}))?;
    let datasets = list(&about, "datasets");
    let Some(dataset) = with_id(datasets, &args.dataset) else {
        let known = ids(datasets);
        let message = if known.is_empty() {
            format!("The view {view} has no records to export")
        } else {
            format!("The view {view} has no such records. It has {known}")
        };
        outcome.fail(code::NOT_FOUND, "NO_DATASET", message, &args.dataset);
        return Ok(());
    };
    let mut found = Vec::new();
    for page in list(&about["layout"], "pages") {
        tables(list(page, "sections"), &args.dataset, &mut found);
    }
    // The one about all records says best which columns matter.
    let whole = found.iter().find(|t| t["filter"].is_null());
    let Some(table) = whole.or(found.first()) else {
        let message = format!("The view {view} shows these records in no table");
        outcome.fail(code::NOT_FOUND, "NO_TABLE", message, &args.dataset);
        return Ok(());
    };
    let Some((filters, filter_words)) = filters(outcome, dataset, &args.filter) else {
        return Ok(());
    };
    let Some((sort, order)) = order(outcome, dataset, table, args.sort.as_deref()) else {
        return Ok(());
    };

    let asked = json!({
        "session": session,
        "view": view,
        "name": dataset["label"].as_str().unwrap_or(&args.dataset),
        "format": args.format,
        "raw": args.raw,
        "allFields": args.columns == "all",
        "about": !args.no_about,
        "replace": args.force,
        "filters": filter_words,
        "order": order,
        "section": table["id"],
        "question": {
            "view": view, "dataset": args.dataset, "filters": filters, "sort": sort,
            "group": table["groupBy"],
        },
    });
    let mut started = ask(service, "export", &asked)?;
    if started["ask"] == "inside-library" {
        if !args.yes {
            let message = "This folder is in a library, and may be synced to others. \
                           Save here anyway with --yes";
            let shown = args.out.display().to_string();
            outcome.fail(code::NOT_WRITABLE, "INSIDE_LIBRARY", message, &shown);
            return Ok(());
        }
        started = service.call("exportAnyway", json!({"job": started["job"]}))?;
    }
    let done = ask(service, "exportStatus", &json!({"job": started["job"]}))?;
    let rows = done["rows"].as_u64().unwrap_or_default();
    let path = done["path"].as_str().unwrap_or_default();
    outcome.line(format!(
        "Exported {} to {path}",
        counted(rows as usize, "row")
    ));
    let shortened = done["shortened"].as_u64().unwrap_or_default();
    if shortened > 0 {
        let message = format!("{shortened} values were too long for a cell and end in [truncated]");
        outcome.warn("SHORTENED", &message, path);
    }
    outcome.data = json!({
        "path": path, "rows": rows, "shortened": shortened, "view": view,
        "dataset": args.dataset,
    });
    Ok(())
}

/// The view that was asked for, or the one the app would use.
fn choose_view(
    outcome: &mut Outcome,
    service: &Service,
    session: &Value,
    args: &Export,
) -> Answer<Option<String>> {
    let views = ask(service, "views", &json!({"session": session}))?;
    if let Some(id) = &args.view {
        if with_id(list(&views, "all"), id).is_none() {
            let message = "There is no view with this id";
            outcome.fail(code::NOT_FOUND, "NO_VIEW", message, id);
            return Ok(None);
        }
        return Ok(Some(id.clone()));
    }
    let bound = &views["bound"];
    let saved = bound["view"]
        .as_str()
        .filter(|_| bound["installed"] == true);
    let first = views["matching"][0].as_str();
    let chosen = saved.or(first).or(views["plain"].as_str());
    let chosen = chosen.map(str::to_owned);
    if chosen.is_none() {
        let message = "No view fits this file. Name one with --view";
        let shown = args.file.display().to_string();
        outcome.fail(code::NOT_FOUND, "NO_VIEW", message, &shown);
    }
    Ok(chosen)
}

fn label<'v>(outcome: &mut Outcome, dataset: &'v Value, field: &str) -> Option<&'v str> {
    let fields = list(dataset, "fields");
    let found = with_id(fields, field).and_then(|f| f["label"].as_str());
    if found.is_none() {
        let message = format!("There is no such field. There are {}", ids(fields));
        outcome.fail(code::USAGE, "NO_FIELD", message, field);
    }
    found
}

/// The conditions for the service, and the same in words.
fn filters(
    outcome: &mut Outcome,
    dataset: &Value,
    given: &[String],
) -> Option<(Vec<Value>, Vec<String>)> {
    let mut fields: Vec<(&str, Vec<&str>)> = Vec::new();
    for filter in given {
        let Some((field, value)) = filter.split_once('=') else {
            let message = "Write a filter as field=value";
            outcome.fail(code::USAGE, "INVALID_FILTER", message, filter);
            return None;
        };
        match fields.iter_mut().find(|(f, _)| *f == field) {
            Some((_, values)) => values.push(value),
            None => fields.push((field, vec![value])),
        }
    }
    let mut conditions = Vec::new();
    let mut words = Vec::new();
    for (field, values) in fields {
        let label = label(outcome, dataset, field)?;
        let each = values.iter().map(|value| match *value {
            "" => json!({"field": field, "missing": true}),
            value => json!({"field": field, "equals": value}),
        });
        conditions.push(json!({"any": each.collect::<Vec<_>>()}));
        let each = values
            .iter()
            .map(|v| if v.is_empty() { "Not stated" } else { v });
        words.push(format!(
            "{label}: {}",
            each.collect::<Vec<_>>().join(" or ")
        ));
    }
    Some((conditions, words))
}

/// The order for the service, and the same in words. The table has its own.
fn order(
    outcome: &mut Outcome,
    dataset: &Value,
    table: &Value,
    given: Option<&str>,
) -> Option<(Value, String)> {
    let group = match table["groupBy"].as_str() {
        Some(group) => Some(format!(
            "{}, first to last",
            label(outcome, dataset, group)?
        )),
        None => None,
    };
    let (field, down) = match given {
        Some(given) => match given.rsplit_once(':') {
            Some((field, "desc")) => (field, true),
            Some((field, "asc")) => (field, false),
            _ => (given, false),
        },
        None => match table["sort"][0].as_str() {
            Some(field) => (field, table["sort"][1] == true),
            None => {
                let order = group.unwrap_or_else(|| "As in the file".to_owned());
                return Some((Value::Null, order));
            }
        },
    };
    let label = label(outcome, dataset, field)?;
    let way = if down {
        "last to first"
    } else {
        "first to last"
    };
    let group = group.map(|g| g + "; then ").unwrap_or_default();
    Some((json!([field, down]), format!("{group}{label}, {way}")))
}
