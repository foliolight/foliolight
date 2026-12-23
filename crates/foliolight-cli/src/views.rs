// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Which view shows a file, and whether a view file is written correctly.

use crate::Setup;
use crate::commands::cannot_open;
use crate::output::{Outcome, code};
use foliolight_core::document::Document;
use foliolight_core::view::{Problem, check};
use foliolight_service::inspect;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_VIEW_BYTES: u64 = 2 * 1024 * 1024;

fn text<'v>(value: &'v Value, name: &str) -> &'v str {
    value[name].as_str().unwrap_or_default()
}

fn list<'v>(value: &'v Value, name: &str) -> &'v [Value] {
    value[name].as_array().map_or(&[], Vec::as_slice)
}

fn words(values: &[Value]) -> String {
    let words: Vec<_> = values.iter().filter_map(Value::as_str).collect();
    words.join(", ")
}

/// Add what the app would make of the file to the answer of `detect`.
pub fn suited(outcome: &mut Outcome, setup: &Setup, file: &Path, document: &Document, fit: bool) {
    let config = &setup.settings.config;
    let data = setup.folders.data.as_deref();
    let found = match inspect::inspect(config, data, file, document, fit) {
        Ok(found) => found,
        Err(failure) => {
            let shown = file.display().to_string();
            outcome.fail(code::GENERAL, "UNREADABLE", failure.detail, &shown);
            return;
        }
    };
    recognition(outcome, &found["recognition"]);
    let chosen = found["chosen"].as_str();
    let used = |id: &str| match (chosen == Some(id), found["saved"] == true) {
        (true, true) => " (saved for this folder)",
        (true, false) => " (would be used)",
        _ => "",
    };
    let views = list(&found, "views");
    let fits = views.iter().any(|v| v["id"].as_str() == chosen);
    let mut label = "Views:   ";
    if let Some(id) = chosen.filter(|_| !fits) {
        outcome.line(format!("{label}{id}{}", used(id)));
        label = "         ";
    }
    for view in views {
        let (id, version) = (text(view, "id"), text(view, "version"));
        outcome.line(format!("{label}{id} {version}{}", used(id)));
        label = "         ";
    }
    if views.is_empty() && chosen.is_none() {
        outcome.line(format!("{label}none; the outline would be shown"));
    }
    if fit {
        fitted(outcome, &found["fit"]);
        compared(outcome, &found["check"]);
    }
    for name in ["recognition", "views", "chosen", "saved", "fit", "check"] {
        if let Some(value) = found.get(name) {
            outcome.data[name] = value.clone();
        }
    }
}

fn recognition(outcome: &mut Outcome, found: &Value) {
    let formats = list(found, "formats");
    let names: Vec<_> = formats.iter().map(|f| text(f, "name")).collect();
    match text(found, "result") {
        "matches" => outcome.line(format!("Matches: {}", names.join(" or "))),
        "looks-like" => outcome.line(format!("Looks like: {}", names.join(" or "))),
        _ => outcome.line("Known format: none"),
    }
    for format in formats {
        for difference in list(format, "differences") {
            let field = text(difference, "field");
            let what = match text(difference, "kind") {
                "missing" => format!("missing field \"{field}\""),
                "wrong-type" => format!("field \"{field}\" has another type"),
                _ => format!("extra field \"{field}\""),
            };
            outcome.line(format!("  {what}"));
        }
    }
}

fn fitted(outcome: &mut Outcome, fit: &Value) {
    if fit.is_null() {
        return;
    }
    outcome.line(match text(fit, "outcome") {
        "fits" => "Fit:     the view fits",
        "differs" => "Fit:     the view fits, with differences",
        _ => "Fit:     the view does not fit",
    });
    for (name, label) in [
        ("missing", "Needed by the view and not in the file"),
        ("blank", "Not stated in the records checked"),
        ("new", "In the file and not shown by the view"),
    ] {
        let values = list(fit, name);
        if !values.is_empty() {
            outcome.line(format!("  {label}: {}", words(values)));
        }
    }
}

fn compared(outcome: &mut Outcome, check: &Value) {
    if check.is_null() {
        return;
    }
    let name = text(check, "name");
    outcome.line(format!(
        "Structure check against {name} (information only):"
    ));
    let issues = list(check, "issues");
    if issues.is_empty() {
        outcome.line("  no differences found in what was checked");
    }
    for issue in issues {
        let line = issue["line"].as_u64().unwrap_or_default();
        outcome.line(format!("  line {line}: {}", text(issue, "message")));
    }
    for (name, note) in [
        ("more", "  There are more differences than are listed."),
        (
            "sampled",
            "  The file is large, so only part of it was checked.",
        ),
        (
            "partial",
            "  Parts of the published format were not checked.",
        ),
    ] {
        if check[name] == true {
            outcome.line(note);
        }
    }
}

/// The text of a view file, if it is small enough to be one.
fn read(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path)?;
    file.take(MAX_VIEW_BYTES + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= MAX_VIEW_BYTES).then_some(bytes))
}

fn counted(count: usize, one: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {one}s"),
    }
}

fn described(problems: &[Problem]) -> Vec<Value> {
    let each = problems.iter();
    each.map(|p| json!({"line": p.line, "column": p.column, "at": p.at, "message": p.message}))
        .collect()
}

fn line(problem: &Problem) -> String {
    let Problem {
        line,
        column,
        at,
        message,
    } = problem;
    let place = if *line == 0 {
        String::new()
    } else {
        format!("line {line}, column {column}: ")
    };
    let at = if at.is_empty() {
        String::new()
    } else {
        format!(" [{at}]")
    };
    format!("  {place}{message}{at}")
}

pub fn validate(setup: &Setup, files: &[PathBuf], strict: bool) -> Outcome {
    let mut outcome = Outcome::new("schema validate");
    let config = &setup.settings.config;
    let data = setup.folders.data.as_deref();
    let mut others = inspect::views_to_build_on(config, data);
    // A file may build on another one that is being checked.
    let given = files.iter().filter_map(|path| {
        let name = path.file_name()?.to_string_lossy();
        let bytes = read(path).ok()??;
        foliolight_core::pack::read_value(&name, &bytes).ok()
    });
    others.extend(given);
    let others: Vec<&Value> = others.iter().collect();
    let mut results = Vec::new();
    for path in files {
        let shown = path.display().to_string();
        let bytes = match read(path) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                let message = "A view file can be at most 2 MB";
                outcome.fail(code::INVALID, "VIEW_INVALID", message, &shown);
                continue;
            }
            Err(error) => {
                cannot_open(&mut outcome, path, &error);
                continue;
            }
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let found = check(&name, &bytes, &others);
        let ok = found.errors.is_empty() && (!strict || found.warnings.is_empty());
        let verdict = if !found.errors.is_empty() {
            format!("not valid ({})", counted(found.errors.len(), "error"))
        } else if found.warnings.is_empty() {
            "valid".to_owned()
        } else {
            let warnings = counted(found.warnings.len(), "warning");
            let word = if ok { "valid" } else { "not valid" };
            format!("{word} ({warnings})")
        };
        outcome.line(format!("{shown}: {verdict}"));
        for problem in found.errors.iter().chain(&found.warnings) {
            outcome.line(line(problem));
        }
        if !ok {
            outcome.fail(code::INVALID, "VIEW_INVALID", verdict.clone(), &shown);
        }
        results.push(json!({
            "path": shown,
            "ok": ok,
            "id": found.id,
            "errors": described(&found.errors),
            "warnings": described(&found.warnings),
        }));
    }
    outcome.data = json!({ "files": results });
    outcome
}
