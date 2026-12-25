// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! What the app would make of one file, for scripts. It decides the same way
//! the window does.

use crate::libraries::{self, Place};
use crate::{Answer, shelf, viewing};
use foliolight_core::config::{Config, Loaded};
use foliolight_core::document::Document;
use foliolight_core::parsers::node::Flow;
use foliolight_core::structure::Effort;
use serde_json::{Value, json};
use std::path::Path;

/// The library a file is in, and its path there.
pub fn in_library(config: &Config, file: &Path) -> Option<(String, String)> {
    let file = file.canonicalize().ok()?;
    config.libraries.iter().find_map(|library| {
        let root = library.path.canonicalize().ok()?;
        let inside = file.strip_prefix(&root).ok()?;
        let names = inside.components().map(|c| c.as_os_str().to_string_lossy());
        Some((library.id.clone(), names.collect::<Vec<_>>().join("/")))
    })
}

/// The view saved for the folder of a file that is inside a library.
fn bound(config: &Config, file: &Path) -> Option<(String, Option<String>)> {
    let (id, relative) = in_library(config, file)?;
    let library = config.libraries.iter().find(|l| l.id == id)?;
    let place = Place::open(library);
    let (_, within) = place.split(&relative);
    let folder = within.rsplit_once('/').map_or("", |p| p.0);
    let types: Vec<&str> = folder.split('/').filter(|n| !n.is_empty()).collect();
    let document_type = place.rules.document_type(&types).map(str::to_owned);
    let view = libraries::binding(config, &place, &relative).map(|b| b.schema.clone());
    Some((view.unwrap_or_default(), document_type))
}

/// How a file compares with the known formats, which views fit it and which
/// one would be used. With `fit`, also what that view does not find in the
/// file, and how the file compares with the published format.
pub fn inspect(
    settings: &Loaded,
    data: Option<&Path>,
    file: &Path,
    document: &Document,
    fit: bool,
) -> Answer<Value> {
    document.build_index(&mut |_| Flow::Continue)?;
    let shelf = shelf::build(settings, data);
    let (saved, document_type) = bound(&settings.config, file).unwrap_or_default();
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let (findings, matching) = viewing::suit(&shelf, document, &name, document_type.as_deref())?;
    let saved = shelf.get(&saved);
    let chosen = saved.or_else(|| matching.first().copied());
    let brief =
        |id: &str, name: &str, version: String| json!({"id": id, "name": name, "version": version});
    let views = matching.iter().map(|v| {
        let v = &v.view;
        brief(&v.id, &v.name, v.version.to_string())
    });
    let recognition = viewing::describe_findings(&shelf, &findings);
    let mut found = json!({
        "recognition": recognition,
        "views": views.collect::<Vec<_>>(),
        "chosen": chosen.map(|v| &v.view.id),
        "saved": saved.is_some(),
    });
    if !fit {
        return Ok(found);
    }
    if let Some(chosen) = chosen {
        let mut result = json!(chosen.view.fits(document)?);
        let new = result["new"].as_array().into_iter().flatten();
        let new = new.filter_map(Value::as_str).map(shelf::words);
        result["new"] = new.collect();
        found["fit"] = result;
    }
    let format = match shelf.known.xml_format(document)? {
        Some(format) => Some(format.to_owned()),
        None => found["recognition"]["formats"][0]["id"]
            .as_str()
            .map(str::to_owned),
    };
    if let Some(format) = format
        && let Some(known) = shelf.known.format(&format)
        && let Some(report) = shelf.known.compare(document, &format, Effort::FULL)?
    {
        let issues = report.issues.iter();
        found["check"] = json!({
            "name": known.name,
            "issues": issues
                .map(|i| json!({"address": i.address, "line": i.line, "message": i.message}))
                .collect::<Vec<_>>(),
            "more": report.more,
            "sampled": report.sampled,
            "partial": report.incomplete_schema,
        });
    }
    Ok(found)
}

/// Every view another view may build on.
pub fn views_to_build_on(settings: &Loaded, data: Option<&Path>) -> Vec<Value> {
    let packs = shelf::packs(settings, data);
    let mut views: Vec<Value> = packs.iter().flat_map(|p| p.views()).cloned().collect();
    views.extend(
        data.map(shelf::own)
            .unwrap_or_default()
            .into_iter()
            .map(|v| v.1),
    );
    views
}
