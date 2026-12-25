// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Finding systems, document types and files in a library folder. Listing
//! uses directory entries only. It never opens a file.

use crate::dates::Millis;
use crate::parsers::node::Flow;
use crate::paths::{PathError, resolve, segments};
use crate::versions::{Compare, Strategy, Versioning, natural_key};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::Metadata;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Optional rules file at the library root. Read, never written.
pub const RULES_FILE: &str = "foliolight-library.yaml";
pub const API_VERSION: &str = "foliolight/library/v1";
/// Comments file kept beside documents. Never listed as a document.
pub const COMMENTS_FILE: &str = ".foliolight-comments.yaml";
/// A view pack a provider ships with its package. Its files are not documents.
pub const VIEWS_FOLDER: &str = "foliolight-views";

/// Whether a folder, given by its names, is or is inside a views folder.
pub fn holds_views<'a>(folders: impl IntoIterator<Item = &'a str>) -> bool {
    let mut folders = folders.into_iter();
    folders.any(|f| f.eq_ignore_ascii_case(VIEWS_FOLDER))
}

const MAX_PATTERN: usize = 512;
const CANCEL_EVERY: usize = 200;

const DEFAULT_TYPES: [(&str, &str, &[&str]); 5] = [
    (
        "SSP",
        "System Security Plan",
        &["SSP", "System Security Plan"],
    ),
    (
        "SAP",
        "Security Assessment Plan",
        &["SAP", "Assessment Plan", "Security Assessment Plan"],
    ),
    (
        "SAR",
        "Security Assessment Report",
        &["SAR", "Assessment Results", "Security Assessment Report"],
    ),
    (
        "POAM",
        "Plan of Action and Milestones",
        &[
            "POAM",
            "POA&M",
            "POA and M",
            "Plan of Action and Milestones",
        ],
    ),
    ("Other", "Other", &["Other", "Misc", "Supporting"]),
];

#[derive(Debug, Clone)]
struct TypeRule {
    id: String,
    label: Option<String>,
    names: Vec<String>,
    globs: GlobSet,
    regex: Option<Regex>,
}

/// How folders map to systems and document types.
#[derive(Debug, Clone)]
pub struct Rules {
    /// Levels between the library root and a system folder.
    pub system_depth: usize,
    exclude: Vec<String>,
    display_names: BTreeMap<String, String>,
    types: Vec<TypeRule>,
    include: GlobSet,
    leave_out: GlobSet,
    pub versioning: Versioning,
    /// Follow links that stay inside the library.
    pub follow_links: bool,
    pub max_depth: usize,
    pub max_entries: usize,
}

/// A problem in a rules file, with a JSON Pointer to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub pointer: String,
    pub message: String,
}

fn normalize(name: &str) -> String {
    name.split(|c: char| c.is_whitespace() || matches!(c, '-' | '_'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Globs ignore case, because Windows file names do. `*` stays in one level.
fn globs<'a>(
    patterns: impl IntoIterator<Item = &'a str>,
    pointer: &str,
    problems: &mut Vec<Problem>,
) -> GlobSet {
    let mut set = GlobSetBuilder::new();
    for (i, pattern) in patterns.into_iter().enumerate() {
        let glob = GlobBuilder::new(pattern)
            .literal_separator(true)
            .case_insensitive(true)
            .build();
        match glob {
            Ok(glob) if pattern.len() <= MAX_PATTERN => {
                set.add(glob);
            }
            _ => problems.push(Problem {
                pointer: format!("{pointer}/{i}"),
                message: "This pattern cannot be used.".into(),
            }),
        }
    }
    set.build().unwrap_or_else(|_| {
        problems.push(Problem {
            pointer: pointer.to_owned(),
            message: "These patterns are too large together.".into(),
        });
        GlobSet::empty()
    })
}

fn strings(value: Option<&Value>) -> Vec<&str> {
    let items = value.and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn regex(text: &str, pointer: &str, problems: &mut Vec<Problem>) -> Option<Regex> {
    let built = (text.len() <= MAX_PATTERN)
        .then(|| Regex::new(text).ok())
        .flatten();
    if built.is_none() {
        problems.push(Problem {
            pointer: pointer.to_owned(),
            message: "This pattern cannot be used.".into(),
        });
    }
    built
}

impl Default for Rules {
    fn default() -> Self {
        Self::from_layers(&[]).0
    }
}

impl Rules {
    /// Combine the defaults with rule documents. Later ones win. A bad rule is
    /// reported and left out, and the rest still work.
    pub fn from_layers(layers: &[Value]) -> (Self, Vec<Problem>) {
        let mut problems = Vec::new();
        let mut types: Vec<TypeRule> = DEFAULT_TYPES
            .iter()
            .map(|(id, label, names)| TypeRule {
                id: (*id).to_owned(),
                label: Some((*label).to_owned()),
                names: names.iter().map(|n| normalize(n)).collect(),
                globs: GlobSet::empty(),
                regex: None,
            })
            .collect();
        let mut rules = Self {
            system_depth: 1,
            exclude: Vec::new(),
            display_names: BTreeMap::new(),
            types: Vec::new(),
            include: globs(
                [
                    "*.json",
                    "*.xml",
                    "*.yaml",
                    "*.yml",
                    "*.csv",
                    "*.tsv",
                    "*.sarif",
                    "*.xlsx",
                    "*.xlsm",
                    "*.json.gz",
                    "*.xml.gz",
                    "*.csv.gz",
                ],
                "",
                &mut problems,
            ),
            leave_out: globs(["*-schema.json"], "", &mut problems),
            versioning: Versioning::default(),
            follow_links: false,
            max_depth: 8,
            max_entries: 5000,
        };
        for layer in layers {
            rules.apply(layer, &mut types, &mut problems);
        }
        rules.types = types;
        (rules, problems)
    }

    fn apply(&mut self, layer: &Value, types: &mut Vec<TypeRule>, problems: &mut Vec<Problem>) {
        let mut problem = |pointer: &str, message: &str| {
            problems.push(Problem {
                pointer: pointer.to_owned(),
                message: message.to_owned(),
            });
        };
        if let Some(version) = layer.get("apiVersion")
            && version != API_VERSION
        {
            problem(
                "/apiVersion",
                "This rules file is for another version of Foliolight.",
            );
            return;
        }
        if let Some(depth) = layer.pointer("/cspFolders/depth") {
            match depth.as_u64() {
                Some(depth @ 1..=4) => self.system_depth = depth as usize,
                _ => problem("/cspFolders/depth", "Use a number from 1 to 4."),
            }
        }
        if let Some(limit) = layer.pointer("/limits/maxDepth").and_then(Value::as_u64) {
            self.max_depth = limit.clamp(1, 32) as usize;
        }
        match layer.get("followLinks").and_then(Value::as_str) {
            None => {}
            Some("within-root") => self.follow_links = true,
            Some("never" | "none") => self.follow_links = false,
            Some(_) => problem("/followLinks", "Use never or within-root."),
        }
        let excluded = strings(layer.pointer("/cspFolders/exclude"));
        self.exclude.extend(excluded.into_iter().map(normalize));
        if let Some(names) = layer
            .pointer("/cspFolders/displayNames")
            .and_then(Value::as_object)
        {
            for (folder, name) in names {
                if let Some(name) = name.as_str() {
                    self.display_names.insert(folder.clone(), name.to_owned());
                }
            }
        }

        let mut added = Vec::new();
        let listed = layer.get("documentTypes").and_then(Value::as_array);
        for (i, rule) in listed.into_iter().flatten().enumerate() {
            let at = format!("/documentTypes/{i}");
            let Some(id) = rule
                .get("type")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            else {
                problems.push(Problem {
                    pointer: at,
                    message: "Each document type needs a type.".into(),
                });
                continue;
            };
            let matches = rule.get("match");
            let field = |name: &str| matches.and_then(|m| m.get(name));
            added.push(TypeRule {
                id: id.to_owned(),
                label: rule.get("label").and_then(Value::as_str).map(str::to_owned),
                names: strings(field("names")).into_iter().map(normalize).collect(),
                globs: globs(
                    strings(field("glob")),
                    &format!("{at}/match/glob"),
                    problems,
                ),
                regex: field("regex")
                    .and_then(Value::as_str)
                    .and_then(|r| regex(r, &format!("{at}/match/regex"), problems)),
            });
        }
        // The first match wins, so a later layer goes in front.
        types.splice(0..0, added);

        let primary = |name: &str| layer.pointer(&format!("/primaryFiles/{name}"));
        if primary("include").is_some() {
            self.include = globs(
                strings(primary("include")),
                "/primaryFiles/include",
                problems,
            );
        }
        if primary("exclude").is_some() {
            self.leave_out = globs(
                strings(primary("exclude")),
                "/primaryFiles/exclude",
                problems,
            );
        }

        let version = |name: &str| {
            layer
                .pointer(&format!("/versioning/{name}"))
                .and_then(Value::as_str)
        };
        let mut unknown = |name: &str| {
            problems.push(Problem {
                pointer: format!("/versioning/{name}"),
                message: "This value is not known.".into(),
            });
        };
        match version("strategy") {
            None => {}
            Some("auto") => self.versioning.strategy = Strategy::Auto,
            Some("document-date") => self.versioning.strategy = Strategy::DocumentDate,
            Some("filename-pattern") => self.versioning.strategy = Strategy::FileName,
            Some("mtime") => self.versioning.strategy = Strategy::Modified,
            Some(_) => unknown("strategy"),
        }
        match version("compare") {
            None => {}
            Some("date") => self.versioning.compare = Compare::Date,
            Some("semver") => self.versioning.compare = Compare::Semver,
            Some("integer") => self.versioning.compare = Compare::Integer,
            Some("natural") => self.versioning.compare = Compare::Natural,
            Some(_) => unknown("compare"),
        }
        if let Some(pattern) = version("pattern") {
            self.versioning.pattern = regex(pattern, "/versioning/pattern", problems);
        }
    }

    pub fn display_name<'a>(&'a self, folder: &'a str) -> &'a str {
        self.display_names
            .get(folder)
            .map_or(folder, String::as_str)
    }

    /// The label for a document type, such as `System Security Plan`.
    pub fn type_label<'a>(&'a self, id: &'a str) -> &'a str {
        let rule = self.types.iter().find(|r| r.id == id && r.label.is_some());
        rule.and_then(|r| r.label.as_deref()).unwrap_or(id)
    }

    /// Every document type the rules know, with its label.
    pub fn document_types(&self) -> Vec<(&str, &str)> {
        let mut found: Vec<(&str, &str)> = Vec::new();
        for rule in &self.types {
            if !found.iter().any(|(id, _)| *id == rule.id) {
                found.push((&rule.id, self.type_label(&rule.id)));
            }
        }
        found
    }

    fn matching(&self, inside: &[&str]) -> impl Iterator<Item = &TypeRule> {
        let path = inside.join("/");
        let name = normalize(inside.last().copied().unwrap_or(""));
        self.types.iter().filter(move |rule| {
            rule.names.contains(&name)
                || rule.globs.is_match(&path)
                || rule.regex.as_ref().is_some_and(|r| r.is_match(&name))
        })
    }

    /// Document type of a folder, given its path below the system folder. A
    /// nested folder takes the type of its nearest mapped parent.
    pub fn document_type(&self, inside: &[&str]) -> Option<&str> {
        (1..=inside.len())
            .rev()
            .find_map(|end| self.matching(&inside[..end]).next())
            .map(|rule| rule.id.as_str())
    }

    /// Different types whose rules match one folder, for `library verify`.
    pub fn conflicting_types(&self, inside: &[&str]) -> Vec<&str> {
        let mut found: Vec<&str> = Vec::new();
        for rule in self.matching(inside) {
            if !found.contains(&rule.id.as_str()) {
                found.push(&rule.id);
            }
        }
        if found.len() > 1 { found } else { Vec::new() }
    }

    pub fn is_primary(&self, name: &str) -> bool {
        self.include.is_match(name) && !self.leave_out.is_match(name)
    }

    pub fn is_excluded_system(&self, name: &str) -> bool {
        self.exclude.contains(&normalize(name))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A system (cloud service provider) folder.
    System,
    Folder,
    /// A document Foliolight can read.
    Document,
    /// A supporting file, such as a picture or PDF.
    Attachment,
    /// A link that is not followed.
    Link,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub display_name: String,
    /// Path below the library root, with `/` between names.
    pub path: String,
    pub kind: EntryKind,
    pub document_type: Option<String>,
    pub size: u64,
    pub modified: Option<Millis>,
    /// Stored in the cloud. Reading it would make the sync client download it.
    pub cloud_only: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// The folder has more entries than the limit.
    pub more: bool,
    /// Entries that could not be read, or whose names cannot be shown safely.
    pub unreadable: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListError {
    Path(PathError),
    TooDeep,
    Denied,
    Unreadable,
    Cancelled,
}

impl From<PathError> for ListError {
    fn from(error: PathError) -> Self {
        Self::Path(error)
    }
}

fn is_ignored(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with('.')
        || lower.starts_with("~$")
        || matches!(lower.as_str(), "desktop.ini" | "thumbs.db" | RULES_FILE)
        || [".tmp", ".partial", ".crdownload"]
            .iter()
            .any(|end| lower.ends_with(end))
}

#[cfg(windows)]
fn attributes(meta: &Metadata) -> (bool, bool) {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    // Offline, recall on open, recall on data access.
    const CLOUD: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
    let bits = meta.file_attributes();
    (bits & HIDDEN_OR_SYSTEM != 0, bits & CLOUD != 0)
}

#[cfg(target_os = "macos")]
fn attributes(meta: &Metadata) -> (bool, bool) {
    use std::os::macos::fs::MetadataExt;
    const HIDDEN: u32 = 0x8000;
    const DATALESS: u32 = 0x4000_0000;
    let bits = meta.st_flags();
    (bits & HIDDEN != 0, bits & DATALESS != 0)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn attributes(_meta: &Metadata) -> (bool, bool) {
    (false, false)
}

pub fn modified(meta: &Metadata) -> Option<Millis> {
    let time = meta.modified().ok()?;
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).ok(),
        Err(before) => i64::try_from(before.duration().as_millis())
            .ok()
            .map(|m| -m),
    }
}

/// True if reading this file would download it.
pub fn is_cloud_only(meta: &Metadata) -> bool {
    attributes(meta).1
}

/// List one folder. `relative` is empty for the library root.
pub fn list(
    root: &Path,
    relative: &str,
    rules: &Rules,
    progress: &mut dyn FnMut() -> Flow,
) -> Result<Listing, ListError> {
    let parents = segments(relative)?;
    if parents.len() >= rules.max_depth {
        return Err(ListError::TooDeep);
    }
    let folder = resolve(root, relative, rules.follow_links)?;
    let entries = std::fs::read_dir(folder).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => ListError::Denied,
        _ => ListError::Unreadable,
    })?;
    let level = parents.len() + 1;
    let of_views = holds_views(parents.iter().copied());
    let mut listing = Listing::default();
    for (i, entry) in entries.enumerate() {
        if i.is_multiple_of(CANCEL_EVERY) && progress() == Flow::Stop {
            return Err(ListError::Cancelled);
        }
        // `DirEntry::metadata` does not follow links.
        let Ok((entry, mut meta)) = entry.and_then(|e| e.metadata().map(|m| (e, m))) else {
            listing.unreadable += 1;
            continue;
        };
        let raw_name = entry.file_name();
        let name = raw_name.to_string_lossy().into_owned();
        let (hidden, mut cloud_only) = attributes(&meta);
        if hidden || is_ignored(&name) {
            continue;
        }
        if raw_name.to_str().is_none() || segments(&name).is_err() || name.contains('/') {
            listing.unreadable += 1;
            continue;
        }
        let path = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        let mut link = meta.file_type().is_symlink();
        if link && rules.follow_links && resolve(root, &path, true).is_ok() {
            match std::fs::metadata(entry.path()) {
                Ok(target) => {
                    link = false;
                    meta = target;
                    // Reading the link reads the target.
                    cloud_only = is_cloud_only(&meta);
                }
                Err(_) => {
                    listing.unreadable += 1;
                    continue;
                }
            }
        }
        if level <= rules.system_depth && meta.is_dir() && rules.is_excluded_system(&name) {
            continue;
        }
        if listing.entries.len() == rules.max_entries {
            listing.more = true;
            break;
        }
        let kind = if link {
            EntryKind::Link
        } else if meta.is_dir() {
            if level == rules.system_depth {
                EntryKind::System
            } else {
                EntryKind::Folder
            }
        } else if !of_views && rules.is_primary(&name) {
            EntryKind::Document
        } else {
            EntryKind::Attachment
        };
        let in_views = of_views || (meta.is_dir() && holds_views([name.as_str()]));
        let document_type = if in_views {
            None
        } else {
            let mut inside: Vec<&str> = parents.iter().skip(rules.system_depth).copied().collect();
            if meta.is_dir() && level > rules.system_depth {
                inside.push(&name);
            }
            rules.document_type(&inside).map(str::to_owned)
        };
        listing.entries.push(Entry {
            display_name: if kind == EntryKind::System {
                rules.display_name(&name).to_owned()
            } else {
                name.clone()
            },
            name,
            path,
            kind,
            document_type,
            size: if meta.is_dir() { 0 } else { meta.len() },
            modified: modified(&meta),
            cloud_only,
        });
    }
    listing.entries.sort_by_cached_key(|e| {
        let folder = matches!(e.kind, EntryKind::System | EntryKind::Folder);
        (!folder, natural_key(&e.display_name), e.name.clone())
    });
    Ok(listing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn library(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "not read").unwrap();
        }
        dir
    }

    fn names(root: &Path, folder: &str, rules: &Rules) -> Vec<String> {
        let found = list(root, folder, rules, &mut || Flow::Continue).unwrap();
        found.entries.into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn default_layout() {
        let dir = library(&[
            "Aster/SSP/ssp-2.json",
            "Aster/SSP/ssp-10.json",
            "Aster/SSP/diagram.png",
            "Aster/SSP/.foliolight-comments.yaml",
            "Aster/SSP/~$lock.docx",
            "Aster/Plan_of-Action  and Milestones/2026/poam.xml",
            "Aster/Strange/x.json",
            "foliolight-library.yaml",
        ]);
        let rules = Rules::default();
        let root = list(dir.path(), "", &rules, &mut || Flow::Continue).unwrap();
        assert_eq!(root.entries.len(), 1);
        assert_eq!(root.entries[0].kind, EntryKind::System);
        let system = list(dir.path(), "Aster", &rules, &mut || Flow::Continue).unwrap();
        let types: Vec<_> = system
            .entries
            .iter()
            .map(|e| e.document_type.as_deref())
            .collect();
        assert_eq!(types, [Some("POAM"), Some("SSP"), None]);
        assert_eq!(
            names(dir.path(), "Aster/SSP", &rules),
            ["diagram.png", "ssp-2.json", "ssp-10.json"]
        );
        let nested = "Aster/Plan_of-Action  and Milestones/2026";
        let nested = list(dir.path(), nested, &rules, &mut || Flow::Continue).unwrap();
        assert_eq!(nested.entries[0].document_type.as_deref(), Some("POAM"));
        assert_eq!(nested.entries[0].kind, EntryKind::Document);
    }

    #[test]
    fn custom_rules_go_first() {
        let (rules, problems) = Rules::from_layers(&[
            json!({
                "apiVersion": API_VERSION,
                "cspFolders": {"exclude": ["_archive"], "displayNames": {"BW": "Brightwater"}},
                "documentTypes": [
                    {"type": "SAR", "match": {"glob": ["Assessment/*/Results"]}},
                    {"type": "ConMon", "label": "Monthly reports", "match": {"names": ["Monthly"]}},
                    {"type": "POAM", "match": {"regex": "^plan of action.*$"}},
                ],
                "versioning": {"strategy": "mtime"}
            }),
            json!({"documentTypes": [{"type": "Mine", "match": {"names": ["monthly"]}}]}),
        ]);
        assert_eq!(problems, []);
        assert_eq!(rules.document_type(&["Monthly"]), Some("Mine"));
        assert_eq!(rules.conflicting_types(&["Monthly"]), ["Mine", "ConMon"]);
        assert_eq!(
            rules.document_type(&["assessment", "2026", "results"]),
            Some("SAR")
        );
        assert_eq!(rules.document_type(&["Assessment", "Results"]), None);
        assert_eq!(rules.document_type(&["Plan of Action 2026"]), Some("POAM"));
        assert_eq!(rules.type_label("ConMon"), "Monthly reports");
        assert_eq!(rules.versioning.strategy, Strategy::Modified);
        let dir = library(&["BW/SSP/a.json", "_Archive/SSP/a.json"]);
        let root = list(dir.path(), "", &rules, &mut || Flow::Continue).unwrap();
        assert_eq!(root.entries.len(), 1);
        assert_eq!(root.entries[0].display_name, "Brightwater");
    }

    #[test]
    fn bad_rules_are_reported_and_the_rest_work() {
        let (rules, problems) = Rules::from_layers(&[json!({
            "documentTypes": [
                {"type": "A", "match": {"regex": "("}},
                {"match": {}},
                {"type": "B", "match": {"names": ["b"]}}
            ],
            "versioning": {"strategy": "newest"}
        })]);
        let at: Vec<_> = problems.iter().map(|p| p.pointer.as_str()).collect();
        assert_eq!(
            at,
            [
                "/documentTypes/0/match/regex",
                "/documentTypes/1",
                "/versioning/strategy"
            ]
        );
        assert_eq!(rules.document_type(&["B"]), Some("B"));
        let (_, problems) = Rules::from_layers(&[json!({"apiVersion": "foliolight/library/v9"})]);
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn limits_and_cancelling() {
        let dir = library(&["A/1.json", "A/2.json", "A/3.json"]);
        let rules = Rules {
            max_entries: 2,
            ..Rules::default()
        };
        let found = list(dir.path(), "A", &rules, &mut || Flow::Continue).unwrap();
        assert!(found.more && found.entries.len() == 2);
        let stopped = list(dir.path(), "A", &rules, &mut || Flow::Stop);
        assert_eq!(stopped, Err(ListError::Cancelled));
        let outside = list(dir.path(), "../", &rules, &mut || Flow::Continue);
        assert_eq!(outside, Err(ListError::Path(PathError::NotAllowed)));
        let deep = list(dir.path(), "a/b/c/d/e/f/g/h", &rules, &mut || {
            Flow::Continue
        });
        assert_eq!(deep, Err(ListError::TooDeep));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_shown_but_not_followed() {
        let dir = library(&["A/SSP/x.json"]);
        std::os::unix::fs::symlink("/", dir.path().join("A/away")).unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("A/loop")).unwrap();
        let mut rules = Rules::default();
        let kinds = |rules: &Rules| {
            let found = list(dir.path(), "A", rules, &mut || Flow::Continue).unwrap();
            let mut kinds: Vec<_> = found
                .entries
                .into_iter()
                .map(|e| (e.name, e.kind))
                .collect();
            kinds.sort_by(|a, b| a.0.cmp(&b.0));
            kinds
        };
        assert_eq!(kinds(&rules)[1], ("away".into(), EntryKind::Link));
        assert_eq!(kinds(&rules)[2], ("loop".into(), EntryKind::Link));
        rules.follow_links = true;
        assert_eq!(kinds(&rules)[1].1, EntryKind::Link);
        assert_eq!(kinds(&rules)[2].1, EntryKind::Folder);
        // A loop ends at the depth limit.
        let deep = ["A/loop"; 4].join("/");
        assert_eq!(
            list(dir.path(), &deep, &rules, &mut || Flow::Continue),
            Err(ListError::TooDeep)
        );
    }
}
