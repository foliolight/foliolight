// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Libraries the user added, their rules, and which file is the newest.

use crate::failure::{Answer, Failure};
use crate::plain_path;
use foliolight_core::archive::Archive;
use foliolight_core::config::{Binding, Config, FollowLinks, Library, write_whole};
use foliolight_core::dates::Millis;
use foliolight_core::header::{OSCAL_DATE, document_date};
use foliolight_core::library::{self, Entry, EntryKind, Problem, RULES_FILE, Rules, is_cloud_only};
use foliolight_core::parsers::node::Flow;
use foliolight_core::paths::read_small;
use foliolight_core::versions::{Basis, Candidate, natural_key, order};
use foliolight_core::yaml_write::to_yaml;
use foliolight_core::{Limits, parsers::yaml, paths};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Files opened on their own, outside any library.
pub const LOOSE: &str = "file:";

/// Only this many files are looked into for a date when a folder is opened.
const MAX_HEADERS: usize = 500;

pub struct Place {
    pub id: String,
    pub root: PathBuf,
    pub rules: Rules,
    pub problems: Vec<Problem>,
}

impl Place {
    pub fn open(library: &Library) -> Self {
        let mut layers = Vec::new();
        let mut problems = Vec::new();
        if library.use_library_file {
            match read_rules(&library.path.join(RULES_FILE)) {
                Ok(Some(rules)) => {
                    // The library is not trusted to decide this.
                    if rules.get("followLinks").and_then(Value::as_str) == Some("within-root") {
                        problems.push(Problem {
                            pointer: "/followLinks".into(),
                            message: "Only the settings on this computer can allow links.".into(),
                        });
                    }
                    layers.push(rules);
                }
                Ok(None) => {}
                Err(message) => problems.push(Problem {
                    pointer: String::new(),
                    message,
                }),
            }
        }
        if !library.rules.is_empty() {
            layers.push(Value::Object(library.rules.clone()));
        }
        let (mut rules, found) = Rules::from_layers(&layers);
        problems.extend(found);
        rules.follow_links = library.follow_links == FollowLinks::WithinRoot;
        Self {
            id: library.id.clone(),
            root: library.path.clone(),
            rules,
            problems,
        }
    }

    pub fn resolve(&self, relative: &str) -> Answer<PathBuf> {
        Ok(paths::resolve(
            &self.root,
            relative,
            self.rules.follow_links,
        )?)
    }

    /// Where a path leads, also when it goes through a zip archive.
    pub fn locate(&self, relative: &str) -> Answer<Location> {
        for (end, _) in relative.match_indices('/') {
            let (archive, inside) = (&relative[..end], &relative[end + 1..]);
            // A folder can have such a name too.
            if is_archive(archive) && self.resolve(archive)?.is_file() {
                paths::segments(inside)?;
                return Ok(Location {
                    file: self.resolve(archive)?,
                    inside: Some(inside.to_owned()),
                });
            }
        }
        Ok(Location {
            file: self.resolve(relative)?,
            inside: None,
        })
    }

    /// The system folder a path is in, and the path below it.
    pub fn split<'p>(&self, relative: &'p str) -> (String, &'p str) {
        let mut slashes = relative.match_indices('/').map(|(i, _)| i);
        match slashes.nth(self.rules.system_depth - 1) {
            Some(end) => (relative[..end].to_owned(), &relative[end + 1..]),
            None => (relative.to_owned(), ""),
        }
    }
}

/// A file on disk, or one inside the archive that is on disk.
#[derive(Debug, Clone)]
pub struct Location {
    pub file: PathBuf,
    pub inside: Option<String>,
}

impl Location {
    /// How to write it for a person, such as in an export.
    pub fn shown(&self) -> PathBuf {
        let file = plain_path(self.file.clone());
        match &self.inside {
            Some(inside) => file.join(inside),
            None => file,
        }
    }

    /// Whether a file inside the archive is there. A file on disk always is.
    pub fn exists(&self) -> Answer<()> {
        match &self.inside {
            Some(inside) if self.archive()?.size_of(inside).is_none() => {
                Err(Failure::new("path-missing"))
            }
            _ => Ok(()),
        }
    }

    /// The content of a file inside an archive, expanded in memory.
    pub fn unpacked(&self, limits: &Limits) -> Answer<Option<Vec<u8>>> {
        let Some(inside) = &self.inside else {
            return Ok(None);
        };
        Ok(Some(self.archive()?.read(inside, limits)?))
    }

    /// The same, for someone who has agreed to download the archive.
    pub fn downloaded(&self, limits: &Limits) -> Answer<Option<Vec<u8>>> {
        let Some(inside) = &self.inside else {
            return Ok(None);
        };
        Ok(Some(Archive::open(&self.file)?.read(inside, limits)?))
    }

    /// The archive, unless reading it would download it.
    fn archive(&self) -> Answer<Archive<std::fs::File>> {
        if is_cloud_only(&std::fs::metadata(&self.file)?) {
            return Err(Failure::new("cloud-only"));
        }
        Ok(Archive::open(&self.file)?)
    }
}

pub fn is_archive(name: &str) -> bool {
    name.to_lowercase().ends_with(".zip")
}

/// List a folder inside an archive, or its top. There is no newest file here,
/// because telling that would mean expanding every one.
fn list_archive(place: &Place, relative: &str, location: &Location) -> Answer<Value> {
    if is_cloud_only(&std::fs::metadata(&location.file)?) {
        return Err(Failure::new("cloud-only"));
    }
    let archive = Archive::open(&location.file)?;
    let folder = location.inside.as_deref().unwrap_or_default();
    let mut items = archive.list(folder);
    if items.is_empty() && !folder.is_empty() {
        return Err(Failure::new("path-missing"));
    }
    items.sort_by_cached_key(|i| (!i.is_folder, natural_key(&i.name), i.name.clone()));
    let more = items.len() > place.rules.max_entries;
    let (_, below) = place.split(relative);
    let entries = items.into_iter().take(place.rules.max_entries).map(|item| {
        let mut types: Vec<&str> = below.split('/').filter(|n| !n.is_empty()).collect();
        if item.is_folder {
            types.push(&item.name);
        }
        let in_views = library::holds_views(types.iter().copied());
        let document_type = (!in_views).then(|| place.rules.document_type(&types));
        let document_type = document_type.flatten();
        let kind = if item.is_folder {
            EntryKind::Folder
        } else if !library::holds_views(relative.split('/'))
            && place.rules.is_primary(&item.name)
            && !item.name.to_lowercase().ends_with(".gz")
        {
            EntryKind::Document
        } else {
            EntryKind::Attachment
        };
        json!({
            "name": item.name,
            "displayName": item.name,
            "path": format!("{relative}/{}", item.name),
            "kind": self::kind(kind),
            "type": document_type,
            "typeLabel": document_type.map(|t| place.rules.type_label(t)),
            "size": item.size,
            "modified": null,
            "cloudOnly": false,
            "tooLarge": false,
            "version": null,
            "inArchive": true,
        })
    });
    let entries: Vec<Value> = entries.collect();
    Ok(json!({
        "path": relative,
        "entries": entries,
        "more": more,
        "unreadable": if folder.is_empty() { archive.left_out } else { 0 },
        "orderDiffersFromDisk": false,
    }))
}

fn read_rules(path: &Path) -> Result<Option<Value>, String> {
    // A link could lead anywhere, so only a real file counts.
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() <= 1024 * 1024 => {}
        Ok(_) => return Err("The library rules file is not a normal file.".into()),
        Err(_) => return Ok(None),
    }
    let bytes = std::fs::read(path).map_err(|_| "The library rules file cannot be read.")?;
    match yaml::parse(&bytes, &Limits::default()) {
        Ok(tree) => Ok(Some(tree.to_json())),
        Err(e) => Err(format!(
            "The library rules file has a mistake on line {}.",
            e.line
        )),
    }
}

pub type FileKey = (PathBuf, u64, Option<Millis>);

/// Dates read from inside files, kept while the app is open.
#[derive(Default)]
pub struct Dates(Mutex<HashMap<FileKey, Option<Millis>>>);

impl Dates {
    pub fn of(&self, path: PathBuf, entry: &Entry, limits: &Limits) -> Option<Millis> {
        self.read((path, entry.size, entry.modified), limits)
    }

    pub fn read(&self, key: FileKey, limits: &Limits) -> Option<Millis> {
        let known = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let found = known().get(&key).copied();
        found.unwrap_or_else(|| {
            let date = document_date(&key.0, &[OSCAL_DATE], limits);
            known().insert(key, date);
            date
        })
    }
}

fn kind(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::System => "system",
        EntryKind::Folder => "folder",
        EntryKind::Document => "document",
        EntryKind::Attachment => "attachment",
        EntryKind::Link => "link",
    }
}

fn basis(basis: Basis) -> &'static str {
    match basis {
        Basis::DocumentDate => "document-date",
        Basis::FileName => "file-name",
        Basis::Modified => "modified",
    }
}

/// Whether a type is about one document over time. "Other" is a mix.
pub fn has_versions(document_type: Option<&str>) -> bool {
    document_type.is_some_and(|t| t != "Other")
}

/// List a folder for the window. Contents are not read, except the date near
/// the start of each document when the folder holds versions of a document.
pub fn list(
    place: &Place,
    relative: &str,
    config: &Config,
    pins: &BTreeMap<String, String>,
    dates: &Dates,
) -> Answer<Value> {
    let location = place.locate(relative)?;
    if location.inside.is_some() || (is_archive(relative) && location.file.is_file()) {
        return list_archive(place, relative, &location);
    }
    let listing = library::list(&place.root, relative, &place.rules, &mut || Flow::Continue)?;
    let limits = config.limits();
    let mut order_of: HashMap<usize, Value> = HashMap::new();
    let mut disagree = false;
    // Files shown with different views are different documents, so each view
    // has its own newest file.
    let mut groups: BTreeMap<Option<&str>, Vec<usize>> = BTreeMap::new();
    for (i, entry) in listing.entries.iter().enumerate() {
        if entry.kind == EntryKind::Document && has_versions(entry.document_type.as_deref()) {
            let view = binding(config, place, &entry.path).map(|b| b.schema.as_str());
            groups.entry(view).or_default().push(i);
        }
    }
    let mut read = 0;
    for members in groups.values() {
        let candidates: Vec<Candidate> = members
            .iter()
            .map(|&i| {
                let entry = &listing.entries[i];
                let mut document_date = None;
                if members.len() > 1 && !entry.cloud_only && read < MAX_HEADERS {
                    read += 1;
                    document_date = dates.of(place.root.join(&entry.path), entry, &limits);
                }
                Candidate {
                    name: entry.name.clone(),
                    modified: entry.modified,
                    document_date,
                }
            })
            .collect();
        let ranked = order(&candidates, &place.rules.versioning);
        disagree |= ranked.disk_disagrees;
        let is_pinned = |index: usize| {
            pins.contains_key(&pin_key(&place.id, &listing.entries[members[index]].path))
        };
        let pinned = ranked.files.iter().find(|f| is_pinned(f.index));
        let current = pinned.or(ranked.files.first()).map(|f| f.index);
        for (rank, file) in ranked.files.iter().enumerate() {
            order_of.insert(
                members[file.index],
                json!({
                    "rank": rank,
                    "current": current == Some(file.index),
                    "pinned": pinned.is_some_and(|p| p.index == file.index),
                    "basis": basis(file.basis),
                    "estimated": file.estimated && ranked.files.len() > 1,
                    "date": candidates[file.index].document_date,
                }),
            );
        }
    }
    let entries: Vec<Value> = listing
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            json!({
                "name": e.name,
                "displayName": e.display_name,
                "path": e.path,
                // An archive opens like a folder, unless that would download it.
                "kind": if e.kind == EntryKind::Attachment && is_archive(&e.name) && !e.cloud_only {
                    "archive"
                } else {
                    kind(e.kind)
                },
                "type": e.document_type,
                "typeLabel": e.document_type.as_deref().map(|t| place.rules.type_label(t)),
                "size": e.size,
                "modified": e.modified,
                "cloudOnly": e.cloud_only,
                "tooLarge": e.kind == EntryKind::Document && e.size > limits.max_file_bytes,
                "version": order_of.get(&i),
            })
        })
        .collect();
    Ok(json!({
        "path": relative,
        "entries": entries,
        "more": listing.more,
        "unreadable": listing.unreadable,
        "orderDiffersFromDisk": disagree,
    }))
}

pub fn pin_key(library: &str, path: &str) -> String {
    format!("{library}/{path}")
}

const PINS: &str = "pins.yaml";
const MAX_PINS: u64 = 4 * 1024 * 1024;

/// The files chosen as current, as `library/path`.
pub fn read_pins(data: &Path) -> BTreeMap<String, String> {
    let read = read_small(&data.join(PINS), MAX_PINS).ok();
    let tree = read.and_then(|bytes| yaml::parse(&bytes, &Limits::default()).ok());
    let value = tree.map(|t| t.to_json()).unwrap_or_default();
    let pins = value.get("pins").and_then(Value::as_object);
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    pins.into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), text(value)))
        .collect()
}

pub fn write_pins(data: &Path, pins: &BTreeMap<String, String>) -> io::Result<()> {
    let text = to_yaml(&json!({"apiVersion": "foliolight/pins/v1", "pins": pins}));
    std::fs::create_dir_all(data)?;
    write_whole(&data.join(PINS), text.as_bytes())
}

/// Take a library out of the settings, with everything that was chosen for
/// it. Another one may get its id later.
pub fn forget_in(config: &mut Config, pins: &mut BTreeMap<String, String>, id: &str) {
    config.libraries.retain(|l| l.id != id);
    config.schema_bindings.retain(|b| b.matches.library != id);
    config.comments.noticed.retain(|l| l != id);
    let prefix = pin_key(id, "");
    pins.retain(|key, _| !key.starts_with(&prefix));
}

/// The same without the app running. The settings have to be saved, and after
/// them the pins that are left, if some are gone.
pub fn forget(config: &mut Config, data: &Path, id: &str) -> Option<BTreeMap<String, String>> {
    let mut pins = read_pins(data);
    let before = pins.len();
    forget_in(config, &mut pins, id);
    (pins.len() != before).then_some(pins)
}

/// The saved view for a file: the closest folder wins, and a rule for a file
/// name wins over one for the whole folder.
pub fn binding<'c>(config: &'c Config, place: &Place, relative: &str) -> Option<&'c Binding> {
    let (system, inside) = place.split(relative);
    let (folder, name) = inside.rsplit_once('/').unwrap_or(("", inside));
    let types: Vec<&str> = folder.split('/').filter(|n| !n.is_empty()).collect();
    let document_type = place.rules.document_type(&types);
    config
        .schema_bindings
        .iter()
        .filter(|b| {
            let m = &b.matches;
            let below = |rest: &str| rest.is_empty() || rest.starts_with('/');
            m.library == place.id
                && m.csp == system
                && if m.exact {
                    folder == m.folder
                } else {
                    m.folder.is_empty() || folder.strip_prefix(&m.folder).is_some_and(below)
                }
                && m.document_type
                    .as_deref()
                    .is_none_or(|t| Some(t) == document_type)
                && m.file_glob.as_deref().is_none_or(|g| wildcard(g, name))
        })
        .max_by_key(|b| (b.matches.folder.len(), b.matches.file_glob.is_some()))
}

/// `*` stands for any text. Case is ignored, as Windows does.
pub fn wildcard(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.to_lowercase(), name.to_lowercase());
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// A new library for a folder the user chose.
pub fn describe(folder: PathBuf, existing: &[Library]) -> Answer<Library> {
    if !folder.is_dir() {
        return Err(Failure::new("folder-unreadable"));
    }
    let name = folder.file_name().map_or_else(
        || folder.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    let base: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let base = match base.trim_matches('-') {
        "" => "library",
        base => base,
    };
    let mut id = base.to_owned();
    let mut number = 1;
    while existing.iter().any(|l| l.id == id) {
        number += 1;
        id = format!("{base}-{number}");
    }
    Ok(Library {
        id,
        name,
        path: folder,
        rules: serde_json::Map::new(),
        use_library_file: true,
        follow_links: FollowLinks::None,
        reviewed: Vec::new(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn wildcards() {
        for (pattern, name, fits) in [
            ("vdr-*.json", "VDR-2026-10.json", true),
            ("vdr-*.json", "vdr-2026.xml", false),
            ("a*b*c", "a1b2b3c", true),
            ("a*b*c", "ab", false),
            ("*", "", true),
            ("same.json", "same.json", true),
            ("same.json", "same.json2", false),
            ("a*a", "a", false),
        ] {
            assert_eq!(wildcard(pattern, name), fits, "{pattern} {name}");
        }
    }

    #[test]
    fn system_part_of_a_path() {
        let library = describe(std::env::temp_dir(), &[]).unwrap();
        let place = Place::open(&library);
        assert_eq!(place.split("A/SSP/a.json"), ("A".into(), "SSP/a.json"));
        assert_eq!(place.split("Aster"), ("Aster".into(), ""));
        assert_eq!(place.split("é/x"), ("é".into(), "x"));
    }
}
