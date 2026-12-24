// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Every view in use: from the packs inside the program and the user's own.

use crate::failure::{Answer, Failure};
use crate::packs;
use foliolight_core::config::{Loaded, write_whole};
use foliolight_core::pack::{self, Files, Pack, Shelf, Trust};
use foliolight_core::paths::segments;
use foliolight_core::view::{humanize, is_id};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type File = (&'static str, &'static [u8]);
const BUNDLED: &[&[File]] = include!(concat!(env!("OUT_DIR"), "/packs.rs"));

/// The folder of the user's own views, inside the settings folder.
pub const OWN: &str = "views";
const MAX_OWN: usize = 500;
const MAX_VIEW_BYTES: u64 = 2 * 1024 * 1024;

/// The packs inside the program. The tests read every one, so a mistake in
/// them cannot reach a release.
pub fn bundled() -> Vec<Pack> {
    // They cannot change while the program runs, so they are read once.
    static READ: OnceLock<Vec<Pack>> = OnceLock::new();
    let read = |files: &&[File]| {
        let files: Files<'_> = files.iter().map(|(n, b)| ((*n).to_owned(), *b)).collect();
        pack::read(&files, Trust::BuiltIn).ok()
    };
    READ.get_or_init(|| BUNDLED.iter().filter_map(read).collect())
        .clone()
}

/// The user's own views, with the file each is in.
pub fn own(data: &Path) -> Vec<(String, Value)> {
    let Ok(list) = std::fs::read_dir(data.join(OWN)) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = list.flatten().map(|e| e.path()).collect();
    paths.sort();
    let mut found = Vec::new();
    for path in paths.into_iter().take(MAX_OWN) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let is_view = [".view.yaml", ".view.yml", ".view.json"]
            .iter()
            .any(|e| name.ends_with(e));
        let small = path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_VIEW_BYTES);
        if is_view && small {
            let value = std::fs::read(&path)
                .ok()
                .and_then(|bytes| pack::read_value(&name, &bytes).ok());
            // A view that cannot be read is listed as a problem.
            found.push((name.into_owned(), value.unwrap_or(Value::Null)));
        }
    }
    found
}

/// Every pack from outside that is in use, with the hash that names it.
pub type Outside = Vec<(String, Pack)>;

/// Every pack in use.
pub fn packs(settings: &Loaded, data: Option<&Path>) -> Vec<Pack> {
    beside(settings, &packs::active(settings, data))
}

/// The packs of the program that are switched on, and these from outside.
fn beside(settings: &Loaded, outside: &Outside) -> Vec<Pack> {
    let mut packs = bundled();
    packs.retain(|p| settings.config.is_pack_enabled(&p.id));
    packs.extend(outside.iter().map(|o| o.1.clone()));
    packs
}

pub fn build(settings: &Loaded, data: Option<&Path>) -> Shelf {
    build_with(settings, data, &packs::active(settings, data))
}

pub fn build_with(settings: &Loaded, data: Option<&Path>, outside: &Outside) -> Shelf {
    let own = data.map(own).unwrap_or_default();
    Shelf::new(&beside(settings, outside), &own)
}

pub fn trust_word(trust: Trust) -> &'static str {
    match trust {
        Trust::BuiltIn => "built-in",
        Trust::Signed => "signed",
        Trust::Pinned => "pinned",
        Trust::Unsigned => "unsigned",
    }
}

/// A field name as words, for one the view does not name.
pub fn words(name: &str) -> String {
    humanize(name)
}

fn id_of(value: &Value) -> Option<&str> {
    value.pointer("/metadata/id").and_then(Value::as_str)
}

/// The file of one of the user's own views.
pub fn own_file(data: &Path, id: &str) -> Option<PathBuf> {
    let found = own(data).into_iter().find(|(_, v)| id_of(v) == Some(id));
    found.map(|(name, _)| data.join(OWN).join(name))
}

/// Add a view to the user's own, or replace the one with this id.
pub fn save_own(
    settings: &Loaded,
    data: Option<&Path>,
    id: &str,
    text: &str,
    replace: bool,
) -> Answer<PathBuf> {
    let data = data.ok_or_else(|| Failure::new("settings-not-saved"))?;
    // The id becomes a file name, so it is checked here and not only before.
    if !is_id(id) || id.starts_with("builtin:") || segments(&id.replace('/', ".")).is_err() {
        return Err(Failure::with("view-id", id));
    }
    let failed = |e: std::io::Error| Failure::with("view-not-saved", e.to_string());
    let folder = data.join(OWN);
    let before = own_file(data, id);
    let packs = packs(settings, Some(data));
    let from_pack = packs
        .iter()
        .flat_map(Pack::views)
        .any(|v| id_of(v) == Some(id));
    if from_pack || before.is_some() && !replace {
        return Err(Failure::with("view-exists", id));
    }
    let path = match before {
        Some(path) if !path.to_string_lossy().ends_with(".json") => path,
        other => {
            let base = id.replace('/', ".");
            let mut path = folder.join(format!("{base}.view.yaml"));
            let mut number = 1;
            // Something else may have that name, such as a view with mistakes.
            while path.symlink_metadata().is_ok() {
                number += 1;
                path = folder.join(format!("{base}.{number}.view.yaml"));
            }
            std::fs::create_dir_all(&folder).map_err(failed)?;
            write_whole(&path, text.as_bytes()).map_err(failed)?;
            if let Some(json) = other {
                std::fs::remove_file(json).map_err(failed)?;
            }
            return Ok(path);
        }
    };
    write_whole(&path, text.as_bytes()).map_err(failed)?;
    Ok(path)
}
