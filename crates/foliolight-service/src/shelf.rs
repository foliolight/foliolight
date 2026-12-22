// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Every view in use: from the packs inside the program and the user's own.

use foliolight_core::config::Config;
use foliolight_core::pack::{self, Files, Pack, Shelf, Trust};
use foliolight_core::view::humanize;
use serde_json::Value;
use std::path::{Path, PathBuf};

type File = (&'static str, &'static [u8]);
const BUNDLED: &[&[File]] = include!(concat!(env!("OUT_DIR"), "/packs.rs"));

/// The folder of the user's own views, inside the settings folder.
pub const OWN: &str = "views";
const MAX_OWN: usize = 500;
const MAX_VIEW_BYTES: u64 = 2 * 1024 * 1024;

/// The packs inside the program. The tests read every one, so a mistake in
/// them cannot reach a release.
pub fn bundled() -> Vec<Pack> {
    let read = |files: &&[File]| {
        let files: Files<'_> = files.iter().map(|(n, b)| ((*n).to_owned(), *b)).collect();
        pack::read(&files, Trust::BuiltIn).ok()
    };
    BUNDLED.iter().filter_map(read).collect()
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

pub fn build(config: &Config, data: Option<&Path>) -> Shelf {
    let mut packs = bundled();
    packs.retain(|p| config.is_pack_enabled(&p.id));
    Shelf::new(&packs, &data.map(own).unwrap_or_default())
}

/// A field name as words, for one the view does not name.
pub fn words(name: &str) -> String {
    humanize(name)
}
