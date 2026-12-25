// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Commands that change the settings, or set up a library: `library add`,
//! `library remove`, `library init`, `csp` and `config`.

use crate::Setup;
use crate::output::{Outcome, code, counted, write_new};
use clap::{Args, Subcommand};
use foliolight_core::Limits;
use foliolight_core::config::{self, Config, FILE, Library, POLICY_FILE, is_locked};
use foliolight_core::library::{self, EntryKind, RULES_FILE};
use foliolight_core::parsers::node::Flow;
use foliolight_core::parsers::yaml;
use foliolight_core::paths::{PathError, read_small, resolve, segments};
use foliolight_service::libraries::{Place, describe, forget, write_pins};
use foliolight_service::plain_path;
use serde_json::{Map, Value, json};
use std::io;
use std::path::{Path, PathBuf};

const TYPES: [&str; 5] = ["SSP", "SAP", "SAR", "POAM", "Other"];
const MAX_NAME: usize = 100;
/// A rules file larger than this is not one.
const MAX_RULES: u64 = 1024 * 1024;

#[derive(Args)]
pub struct Add {
    /// The folder with a folder for each system
    path: PathBuf,
    /// What to call it. The name of the folder without this
    #[arg(long)]
    name: Option<String>,
    /// A short name for commands, in small letters, digits and hyphens
    #[arg(long)]
    id: Option<String>,
}

#[derive(Subcommand)]
pub enum Csp {
    /// Make the folders of a new system
    Scaffold {
        library: String,
        name: String,
        /// The document types to make folders for
        #[arg(long, value_delimiter = ',', default_values = TYPES)]
        types: Vec<String>,
    },
    /// List the systems of a library
    List { library: String },
}

#[derive(Subcommand)]
pub enum ConfigCommand {
    /// Say where the settings are
    Path,
    /// Print one setting
    Get { key: String },
    /// Change one setting
    Set { key: String, value: String },
    /// Check the settings and the policy for mistakes
    Validate,
}

fn find<'s>(outcome: &mut Outcome, setup: &'s Setup, id: &str) -> Option<&'s Library> {
    let found = setup.settings.config.libraries.iter().find(|l| l.id == id);
    if found.is_none() {
        let message = format!("There is no library \"{id}\"");
        outcome.fail(code::NOT_FOUND, "NO_LIBRARY", message, "");
    }
    found
}

/// Whether the settings can be saved without losing something. `fixing` is a
/// setting that gets a new value, so a mistake in it does not matter.
fn may_save<'s>(
    outcome: &mut Outcome,
    setup: &'s Setup,
    key: &str,
    fixing: Option<&str>,
) -> Option<&'s Path> {
    let settings = &setup.settings;
    if is_locked(&settings.locked, key) {
        let message = "Your organization's policy sets this";
        outcome.fail(code::DENIED, "DENIED_BY_POLICY", message, key);
        return None;
    }
    // Saving writes only what was understood.
    let of_policy = |name: &str| name == POLICY_FILE || name.starts_with("policy");
    let mut mistakes = settings.problems.iter();
    if let Some(name) = mistakes.find(|n| !of_policy(n) && Some(n.as_str()) != fixing) {
        let message = "The settings have a mistake here. Correct it first, or it would be lost";
        outcome.fail(code::INVALID, "SETTINGS_MISTAKE", message, name);
        return None;
    }
    let data = setup.folders.data.as_deref();
    if data.is_none() {
        let message = "The settings folder cannot be written to";
        outcome.fail(code::NOT_WRITABLE, "NOT_WRITABLE", message, "");
    }
    data
}

fn save(outcome: &mut Outcome, setup: &Setup, folder: &Path, changed: &Config) -> bool {
    let saved = config::save(folder, changed, &setup.settings.locked);
    if let Err(error) = &saved {
        let file = folder.join(FILE);
        outcome.not_written(error, &file.display().to_string());
    }
    saved.is_ok()
}

pub fn add(setup: &Setup, args: &Add) -> Outcome {
    let mut outcome = Outcome::new("library add");
    // Policy comes before every other reason, so a script can rely on it.
    let Some(data) = may_save(&mut outcome, setup, "libraries", None) else {
        return outcome;
    };
    let shown = args.path.display().to_string();
    let known = &setup.settings.config.libraries;
    let folder = match args.path.canonicalize() {
        Ok(folder) if folder.is_dir() => plain_path(folder),
        _ => {
            let message = "There is no folder here that can be read";
            outcome.fail(code::NOT_FOUND, "NOT_FOUND", message, &shown);
            return outcome;
        }
    };
    let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if let Some(id) = &args.id
        && !(id.chars().all(good) && (1..=MAX_NAME).contains(&id.len()))
    {
        let message = "An id is written in small letters, digits and hyphens";
        outcome.fail(code::USAGE, "INVALID_ID", message, id);
        return outcome;
    }
    let name = args.name.as_deref().map(str::trim);
    if name.is_some_and(|n| n.is_empty() || n.chars().count() > MAX_NAME) {
        let message = format!("A name has 1 to {MAX_NAME} characters");
        outcome.fail(code::USAGE, "INVALID_NAME", message, "");
        return outcome;
    }
    let same = |l: &&Library| l.path.canonicalize().map(plain_path).ok().as_ref() == Some(&folder);
    if let Some(library) = known.iter().find(same) {
        // A script can be run again, but not to give it another id.
        if args.id.as_ref().is_some_and(|id| *id != library.id) {
            let message = format!("This folder is already the library \"{}\"", library.id);
            outcome.fail(code::GENERAL, "LIBRARY_EXISTS", message, &shown);
        } else {
            outcome.line(format!("Already registered as \"{}\"", library.id));
        }
        outcome.data = json!({"id": library.id, "path": library.path, "added": false});
        return outcome;
    }
    if let Some(id) = args
        .id
        .as_ref()
        .filter(|id| known.iter().any(|l| l.id == **id))
    {
        let message = "Another library has this id";
        outcome.fail(code::GENERAL, "LIBRARY_EXISTS", message, id);
        return outcome;
    }
    let mut library = match describe(folder, known) {
        Ok(library) => library,
        Err(failure) => {
            outcome.fail(code::GENERAL, "FAILED", failure.detail, &shown);
            return outcome;
        }
    };
    if let Some(id) = &args.id {
        library.id.clone_from(id);
    }
    if let Some(name) = name {
        name.clone_into(&mut library.name);
    }
    let mut changed = setup.settings.config.clone();
    changed.libraries.push(library.clone());
    if save(&mut outcome, setup, data, &changed) {
        outcome.line(format!(
            "Registered library \"{}\" ({}) at {}",
            library.name,
            library.id,
            library.path.display()
        ));
        outcome.data = json!({"id": library.id, "path": library.path, "added": true});
    }
    outcome
}

pub fn remove(setup: &Setup, id: &str) -> Outcome {
    let mut outcome = Outcome::new("library remove");
    let Some(data) = may_save(&mut outcome, setup, "libraries", None) else {
        return outcome;
    };
    let Some(library) = find(&mut outcome, setup, id) else {
        return outcome;
    };
    let mut changed = setup.settings.config.clone();
    let pins = forget(&mut changed, data, id);
    if save(&mut outcome, setup, data, &changed) {
        // The pins of a library that is gone do no harm.
        if let Some(pins) = pins
            && write_pins(data, &pins).is_err()
        {
            let message = "The versions pinned in this library are still in pins.yaml";
            outcome.warn("NOT_WRITABLE", message, "");
        }
        outcome.line(format!(
            "Removed library \"{}\" from the settings. Its files were not touched.",
            library.name
        ));
        outcome.data = json!({"id": id, "path": library.path});
    }
    outcome
}

/// Rules that change nothing, with examples of what can be changed.
fn starter(name: &str) -> String {
    // A JSON string is a YAML string, whatever the name has in it.
    let name = json!(name);
    format!(
        r#"# How Foliolight reads the folders of this library. Everything is optional.
apiVersion: foliolight/library/v1
kind: Library
metadata:
  name: {name}

# cspFolders:
#   exclude: ["_archive", "Templates"]

# Folders that are not called SSP, SAP, SAR, POAM or Other:
# documentTypes:
#   - type: SSP
#     match:
#       names: ["01 - System Security Plan"]
#   - type: ConMon
#     label: Continuous monitoring
#     match:
#       names: ["ConMon", "Monthly"]
"#
    )
}

pub fn init(setup: &Setup, id: &str, force: bool) -> Outcome {
    let mut outcome = Outcome::new("library init");
    let Some(library) = find(&mut outcome, setup, id) else {
        return outcome;
    };
    let path = library.path.join(RULES_FILE);
    let shown = path.display().to_string();
    let mut kept = None;
    match path.symlink_metadata() {
        Ok(_) if !force => {
            let message = "There is already a rules file. Use --force to replace it";
            outcome.fail(code::NOT_WRITABLE, "RULES_EXIST", message, &shown);
            return outcome;
        }
        // Renaming a link would keep the link and not what it leads to.
        Ok(meta) if !meta.is_file() => {
            let message = "This is not a normal file, so it is left alone";
            outcome.fail(code::NOT_WRITABLE, "RULES_EXIST", message, &shown);
            return outcome;
        }
        Ok(_) => match keep(&path) {
            Ok(copy) => kept = Some(copy),
            Err(error) => {
                outcome.not_written(&error, &shown);
                return outcome;
            }
        },
        Err(_) => {}
    }
    let text = starter(&library.name);
    let written = match kept {
        Some(_) => config::write_whole(&path, text.as_bytes()),
        None => write_new(&path, text.as_bytes()),
    };
    if let Err(error) = written {
        // The old file is still there, so its copy says nothing.
        if let Some(copy) = &kept {
            let _ = std::fs::remove_file(copy);
        }
        outcome.not_written(&error, &shown);
        return outcome;
    }
    outcome.line(format!("Wrote {shown}"));
    if let Some(copy) = &kept {
        outcome.line(format!("The old one is now {}", copy.display()));
    }
    outcome.data = json!({"path": path, "backup": kept});
    outcome
}

/// Copy a file next to itself. An older copy is never replaced.
fn keep(path: &Path) -> io::Result<PathBuf> {
    let bytes = read_small(path, MAX_RULES)?;
    for number in 1..100 {
        let mut name = path.as_os_str().to_owned();
        name.push(match number {
            1 => ".bak".to_owned(),
            _ => format!(".bak{number}"),
        });
        let copy = PathBuf::from(name);
        match write_new(&copy, &bytes) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            written => return written.map(|()| copy),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

pub fn csp(setup: &Setup, command: &Csp) -> Outcome {
    match command {
        Csp::Scaffold {
            library,
            name,
            types,
        } => scaffold(setup, library, name, types),
        Csp::List { library } => systems(setup, library),
    }
}

fn unreadable(outcome: &mut Outcome, library: &Library) {
    let shown = library.path.display().to_string();
    let message = "This library cannot be read";
    outcome.fail(code::GENERAL, "LIB_UNREADABLE", message, &shown);
}

fn systems(setup: &Setup, id: &str) -> Outcome {
    let mut outcome = Outcome::new("csp list");
    let Some(library) = find(&mut outcome, setup, id) else {
        return outcome;
    };
    let place = Place::open(library);
    let mut found = Vec::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        let listing = library::list(&place.root, &folder, &place.rules, &mut || Flow::Continue);
        let Ok(listing) = listing else {
            if folder.is_empty() {
                unreadable(&mut outcome, library);
                return outcome;
            }
            outcome.warn("LIB_UNREADABLE", "This folder cannot be read", &folder);
            continue;
        };
        if listing.more {
            let message = "This folder has more in it than is listed";
            outcome.warn("LIB_MORE", message, &folder);
        }
        for entry in listing.entries {
            match entry.kind {
                EntryKind::System => found.push((entry.path, entry.display_name)),
                // Systems can be further down, below folders that group them.
                EntryKind::Folder if entry.path.split('/').count() < place.rules.system_depth => {
                    folders.push(entry.path);
                }
                _ => {}
            }
        }
    }
    found.sort();
    for (path, name) in &found {
        outcome.line(if path == name {
            path.clone()
        } else {
            format!("{path}  ({name})")
        });
    }
    if found.is_empty() {
        outcome.line("There are no systems in this library");
    }
    let each = found.iter().map(|(p, n)| json!({"path": p, "name": n}));
    outcome.data = json!({"systems": each.collect::<Vec<_>>()});
    outcome
}

fn scaffold(setup: &Setup, id: &str, name: &str, types: &[String]) -> Outcome {
    let mut outcome = Outcome::new("csp scaffold");
    let Some(library) = find(&mut outcome, setup, id) else {
        return outcome;
    };
    if !library.path.is_dir() {
        unreadable(&mut outcome, library);
        return outcome;
    }
    let place = Place::open(library);
    let depth = place.rules.system_depth;
    let parts = segments(name).unwrap_or_default();
    if parts.len() != depth || parts.iter().any(|p| p.starts_with(['.', ' '])) {
        let message = match depth {
            1 => "This cannot be the name of a folder on Windows".to_owned(),
            _ => format!("In this library a system is {depth} folders deep, such as Group/System"),
        };
        outcome.fail(code::USAGE, "INVALID_NAME", message, name);
        return outcome;
    }
    if parts.iter().any(|p| place.rules.is_excluded_system(p)) {
        let message = "The rules of this library leave out folders with this name";
        outcome.fail(code::INVALID, "EXCLUDED_NAME", message, name);
        return outcome;
    }
    // All of them are checked before anything is made.
    let mut wanted: Vec<&str> = Vec::new();
    for of_type in types {
        let known = place.rules.document_types();
        let Some((id, _)) = known
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(of_type))
        else {
            let ids: Vec<_> = known.iter().map(|(id, _)| *id).collect();
            let message = format!("This type is not known here. Known are {}", ids.join(", "));
            outcome.fail(code::USAGE, "UNKNOWN_TYPE", message, of_type);
            return outcome;
        };
        // The rules can come from anyone who can write in the library.
        let is_name = segments(id).is_ok_and(|p| p.len() == 1) && !id.starts_with(['.', ' ']);
        if !is_name {
            let message = "The rules of this library have a type that cannot be a folder name";
            outcome.fail(code::INVALID, "INVALID_TYPE", message, id);
            return outcome;
        }
        if !wanted.contains(id) {
            wanted.push(id);
        }
    }

    let mut existed = Vec::new();
    let mut created = Vec::new();
    let mut path = String::new();
    for part in &parts {
        path = format!("{path}/{part}").trim_start_matches('/').to_owned();
        match make(&place, &path) {
            Ok(true) => {}
            Ok(false) if path == name => existed.push(name.to_owned()),
            Ok(false) => {}
            Err(error) => {
                outcome.not_written(&error, &path);
                return outcome;
            }
        }
    }
    // A folder for the type may be there under another name.
    let listing = library::list(&place.root, name, &place.rules, &mut || Flow::Continue);
    let present: Vec<(String, String)> = listing
        .into_iter()
        .flat_map(|l| l.entries)
        .filter(|e| e.kind == EntryKind::Folder)
        .filter_map(|e| Some((e.document_type?, e.path)))
        .collect();
    for id in wanted {
        if let Some((_, path)) = present.iter().find(|(t, _)| t == id) {
            existed.push(path.clone());
            continue;
        }
        let path = format!("{name}/{id}");
        match make(&place, &path) {
            Ok(true) => created.push(path.clone()),
            Ok(false) => existed.push(path.clone()),
            Err(error) => {
                outcome.not_written(&error, &path);
                continue;
            }
        }
        if place.rules.document_type(&[id]) != Some(id) {
            let message = "The rules of this library do not map this folder to its type";
            outcome.warn("LIB_UNMAPPED_FOLDER", message, &path);
        }
    }
    for (what, paths) in [("Created", &created), ("Already there", &existed)] {
        if !paths.is_empty() {
            outcome.line(format!("{what}: {}", paths.join(", ")));
        }
    }
    outcome.data = json!({"system": name, "created": created, "existed": existed});
    outcome
}

/// Make one folder, and never through a link. `false` when it was there.
fn make(place: &Place, relative: &str) -> io::Result<bool> {
    segments(relative).map_err(|_| io::Error::other("this cannot be the name of a folder"))?;
    let (above, name) = relative.rsplit_once('/').unwrap_or(("", relative));
    let not_here = |_: PathError| io::Error::other("this leads out of the library, or is a link");
    let above = resolve(&place.root, above, false).map_err(not_here)?;
    let path = above.join(name);
    match std::fs::create_dir(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            let path = resolve(&place.root, relative, false);
            if path.map_err(not_here)?.is_dir() {
                Ok(false)
            } else {
                Err(io::Error::other("a file with this name is in the way"))
            }
        }
        Err(error) => Err(error),
    }
}

pub fn config(setup: &Setup, command: &ConfigCommand) -> Outcome {
    match command {
        ConfigCommand::Path => path(setup),
        ConfigCommand::Get { key } => get(setup, key),
        ConfigCommand::Set { key, value } => set(setup, key, value),
        ConfigCommand::Validate => validate(setup),
    }
}

fn path(setup: &Setup) -> Outcome {
    let mut outcome = Outcome::new("config path");
    let file = setup.folders.readable().map(|d| d.join(FILE));
    let writable = setup.folders.data.is_some();
    match &file {
        Some(file) => outcome.line(file.display().to_string()),
        None => outcome.fail(
            code::NOT_FOUND,
            "NO_SETTINGS",
            "There is no settings folder",
            "",
        ),
    }
    if file.is_some() && !writable {
        let message = "This folder cannot be written to, so settings are not saved";
        outcome.warn("NOT_WRITABLE", message, "");
    }
    outcome.data = json!({
        "path": file,
        "exists": file.as_ref().is_some_and(|f| f.is_file()),
        "writable": writable,
    });
    outcome
}

fn no_key(outcome: &mut Outcome, key: &str) {
    let message = "There is no setting with this name";
    outcome.fail(code::NOT_FOUND, "NO_SETTING", message, key);
}

fn get(setup: &Setup, key: &str) -> Outcome {
    let mut outcome = Outcome::new("config get");
    let settings = &setup.settings;
    let Some(value) = config::get(&settings.config, key) else {
        no_key(&mut outcome, key);
        return outcome;
    };
    outcome.line(match &value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    let locked = is_locked(&settings.locked, key);
    outcome.data = json!({"key": key, "value": value, "locked": locked});
    outcome
}

fn set(setup: &Setup, key: &str, given: &str) -> Outcome {
    let mut outcome = Outcome::new("config set");
    let settings = &setup.settings;
    let Some(before) = config::get(&settings.config, key) else {
        no_key(&mut outcome, key);
        return outcome;
    };
    // These hold more than one value can say, and other commands check them.
    if key == "libraries" || key == "schemaBindings" || before.is_object() {
        let message = match key {
            "libraries" => "Use library add and library remove for this",
            "schemaBindings" => "Views are chosen for a folder in the app",
            _ => "This is a group of settings. Name one of them",
        };
        outcome.fail(code::USAGE, "NOT_ONE_SETTING", message, key);
        return outcome;
    }
    let value = if before.is_string() {
        Value::String(given.to_owned())
    } else {
        let read = yaml::parse(given.as_bytes(), &Limits::default());
        read.map_or(Value::Null, |tree| tree.to_json())
    };
    let Some(data) = may_save(&mut outcome, setup, key, Some(key)) else {
        return outcome;
    };
    let changes = Map::from_iter([(key.to_owned(), value.clone())]);
    let Ok(changed) = config::change(settings, &changes) else {
        let message = format!("\"{given}\" cannot be used for this setting. It is now {before}");
        outcome.fail(code::USAGE, "INVALID_VALUE", message, key);
        return outcome;
    };
    if save(&mut outcome, setup, data, &changed) {
        outcome.line(format!("{key} is now {value}"));
        outcome.data = json!({"key": key, "value": value, "before": before});
    }
    outcome
}

fn validate(setup: &Setup) -> Outcome {
    let mut outcome = Outcome::new("config validate");
    let settings = &setup.settings;
    for name in &settings.problems {
        let message = "This could not be used, so the default applies";
        outcome.fail(code::INVALID, "SETTING_IGNORED", message, name);
    }
    if settings.problems.is_empty() {
        let locked = settings.locked.len();
        outcome.line("The settings have no mistakes");
        if locked > 0 {
            outcome.line(format!(
                "Your organization sets {}",
                counted(locked, "setting")
            ));
        }
    }
    outcome.data = json!({"problems": settings.problems, "locked": settings.locked});
    outcome
}
