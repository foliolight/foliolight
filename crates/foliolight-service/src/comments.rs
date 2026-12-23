// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Which comments file belongs to a document, reading and changing it, and
//! collecting the comments of many folders.

use crate::failure::{Answer, Failure};
use crate::libraries::{Dates, LOOSE, Place, binding, has_versions, list};
use foliolight_core::Limits;
use foliolight_core::comments::{
    Comment, Finder, Kind, MAX_BYTES, Scope, Shared, State, Store, pointer,
};
use foliolight_core::config::{Config, Library, beside, write_whole};
use foliolight_core::document::{Document, Shared as SharedDocument};
use foliolight_core::library::{COMMENTS_FILE, is_cloud_only};
use foliolight_core::parsers::node::Flow;
use foliolight_core::paths::read_small;
use foliolight_core::versions::{Candidate, names_version, order};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Another program can change the file at the same moment, but not for long.
const TRIES: usize = 3;
/// Newest files looked through for the comments of one folder.
const MAX_CURRENT: usize = 50;

/// The folder whose comments a document shares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    /// Path inside the library. Empty for the library itself.
    pub folder: String,
    pub system: String,
    pub document_type: Option<String>,
    pub label: String,
    /// The files here are not versions of one document.
    pub mixed: bool,
}

/// The folder of the document type, also for files in folders below it, so
/// that versions kept apart share their comments.
pub fn home(place: &Place, relative: &str) -> Home {
    let own = relative.rsplit_once('/').map_or("", |p| p.0);
    let alone = Home {
        folder: own.to_owned(),
        system: String::new(),
        document_type: None,
        label: String::new(),
        mixed: true,
    };
    if place.id.starts_with(LOOSE) || own.is_empty() {
        return alone;
    }
    let (system, inside) = place.split(own);
    let names: Vec<&str> = inside.split('/').filter(|n| !n.is_empty()).collect();
    let Some(id) = place.rules.document_type(&names) else {
        return Home { system, ..alone };
    };
    let same = |end: &usize| place.rules.document_type(&names[..*end]) == Some(id);
    let end = (1..=names.len()).find(same).unwrap_or(names.len());
    Home {
        folder: format!("{system}/{}", names[..end].join("/")),
        system,
        document_type: Some(id.to_owned()),
        label: place.rules.type_label(id).to_owned(),
        mixed: !has_versions(Some(id)),
    }
}

impl Home {
    /// How this folder's comments name a document.
    pub fn name_of<'p>(&self, relative: &'p str) -> &'p str {
        let below = relative.strip_prefix(&self.folder).unwrap_or(relative);
        below.trim_start_matches('/')
    }

    pub fn path(&self, place: &Place) -> Answer<PathBuf> {
        if self.folder.is_empty() {
            return Ok(place.root.clone());
        }
        place.resolve(&self.folder)
    }

    fn scope(&self) -> Scope {
        Scope {
            csp: self.system.clone(),
            document_type: self.document_type.clone().unwrap_or_default(),
            ..Scope::default()
        }
    }

    /// Whether a comment is about this document. Versions of one document
    /// share all comments. In a mixed folder it has to be made on this file,
    /// or on something that is surely in it.
    pub fn applies(&self, comment: &Comment, name: &str, state: Option<State>) -> bool {
        let kind = comment.anchor.kind;
        !self.mixed
            || comment.seen_in.iter().any(|s| s.file == name)
            || match state {
                Some(State::Attached | State::Relocated) => kind != Kind::File,
                Some(State::Changed) => {
                    !matches!(kind, Kind::JsonPointer | Kind::XmlPath | Kind::File)
                }
                Some(State::Orphaned) | None => false,
            }
    }
}

/// The bytes of a comments file, or `None` when there is none.
fn bytes(folder: &Path) -> Answer<Option<Vec<u8>>> {
    let path = folder.join(COMMENTS_FILE);
    match path.symlink_metadata() {
        // A link could lead anywhere, so only a real file counts.
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(Failure::new("comments-link")),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Failure::with("comments-unread", error.kind().to_string())),
    }
    match read_small(&path, MAX_BYTES as u64) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::FileTooLarge => {
            Err(Failure::with("comments-broken", "The file is too large."))
        }
        Err(error) => Err(Failure::with("comments-unread", error.kind().to_string())),
    }
}

fn parse(bytes: &[u8]) -> Answer<Store> {
    Store::read(bytes).map_err(|e| Failure::with("comments-broken", e.message))
}

/// The comments of a folder, or `None` when it has no comments file.
pub fn load(folder: &Path) -> Answer<Option<Store>> {
    bytes(folder)?.map(|b| parse(&b)).transpose()
}

fn no_write(error: &io::Error) -> Failure {
    Failure::with(
        match error.kind() {
            ErrorKind::PermissionDenied => "comments-denied",
            ErrorKind::ReadOnlyFilesystem => "comments-read-only",
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "comments-full",
            _ => "comments-no-write",
        },
        error.kind().to_string(),
    )
}

/// Someone who marks the comments file as read-only means it, even where the
/// system would let it be replaced.
fn check_marked(folder: &Path) -> Answer<()> {
    match folder.join(COMMENTS_FILE).symlink_metadata() {
        Ok(meta) if meta.permissions().readonly() => {
            Err(no_write(&ErrorKind::PermissionDenied.into()))
        }
        _ => Ok(()),
    }
}

/// Find out whether files can be made and replaced here, by doing it.
pub fn check_writable(folder: &Path) -> Answer<()> {
    check_marked(folder)?;
    let path = beside(&folder.join(COMMENTS_FILE), "test");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    drop(options.open(&path).map_err(|e| no_write(&e))?);
    std::fs::remove_file(&path).map_err(|e| no_write(&e))
}

/// Read the comments, change them and save, unless someone else saved in
/// between. Then it starts again from what they saved.
pub fn change<T>(
    folder: &Path,
    home: &Home,
    mut edit: impl FnMut(&mut Store) -> Answer<T>,
) -> Answer<T> {
    check_marked(folder)?;
    let mut last = Failure::new("comments-busy");
    for _ in 0..TRIES {
        let before = bytes(folder)?;
        let mut store = match &before {
            Some(bytes) => parse(bytes)?,
            None => Store {
                scope: home.scope(),
                ..Store::default()
            },
        };
        let answer = edit(&mut store)?;
        let text = store.to_yaml();
        // Never leave a file behind that cannot be read again.
        Store::read(text.as_bytes()).map_err(|e| Failure::with("comments-limit", e.message))?;
        if bytes(folder)? != before {
            continue;
        }
        match write_whole(&folder.join(COMMENTS_FILE), text.as_bytes()) {
            Ok(()) => return Ok(answer),
            // Windows says this while a scanner or a sync program has the file
            // open, which is over in a moment.
            Err(error) if cfg!(windows) && error.kind() == ErrorKind::PermissionDenied => {
                last = no_write(&error);
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(error) => return Err(no_write(&error)),
        }
    }
    Err(last)
}

/// Whether a folder looks like one that is copied to the cloud.
pub fn is_synced(folder: &Path) -> bool {
    let roots = ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"];
    let known = roots.iter().filter_map(std::env::var_os);
    let mut known = known.filter(|r| !r.is_empty());
    // Windows does not tell capital letters from small ones.
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let inside = |root: &Path| {
        folder.starts_with(root) || (cfg!(windows) && lower(folder).starts_with(lower(root)))
    };
    known.any(|r| inside(Path::new(&r)))
        || folder.components().any(|c| {
            let name = c.as_os_str().to_string_lossy();
            // SharePoint libraries are synced as "Site - Documents".
            name == "OneDrive"
                || name.starts_with("OneDrive - ")
                || name.starts_with("OneDrive-")
                || name.ends_with(" - Documents")
        })
}

/// Which comments to collect. `None` does not limit.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    pub system: Option<String>,
    pub folder: Option<String>,
    pub document_type: Option<String>,
    /// Only the comments of `folder` itself.
    pub only: bool,
}

#[derive(Debug, Default)]
pub struct Found {
    pub comments: Vec<Shared>,
    /// Comments files read.
    pub files: usize,
    /// Folders and comments files that could not be read.
    pub unread: Vec<(String, Failure)>,
}

/// Documents of one home: the newest of each folder, and all by name.
#[derive(Default)]
struct Documents {
    current: Vec<Current>,
    all: HashSet<String>,
}

struct Current {
    path: String,
    size: u64,
    modified: Option<i64>,
    cloud_only: bool,
    pinned: bool,
}

/// What a file is a version of: where it is, without the folders that only say
/// which version it is, and the view it is shown with.
fn series(place: &Place, config: &Config, home: &Home, path: &str) -> (String, Option<String>) {
    let folder = home.name_of(path).rsplit_once('/').map_or("", |(f, _)| f);
    let kept: Vec<_> = folder.split('/').filter(|n| !names_version(n)).collect();
    let view = binding(config, place, path).map(|b| b.schema.clone());
    (kept.join("/"), view)
}

/// The newest file of each series, the newest of all first.
fn newest(
    place: &Place,
    config: &Config,
    dates: &Dates,
    home: &Home,
    current: &[Current],
) -> Vec<String> {
    let limits = config.limits();
    let candidates: Vec<Candidate> = current
        .iter()
        .map(|file| Candidate {
            // The date can be in the name of the folder.
            name: home.name_of(&file.path).replace('/', " "),
            modified: file.modified,
            document_date: (current.len() > 1 && !file.cloud_only)
                .then(|| (place.root.join(&file.path), file.size, file.modified))
                .and_then(|key| dates.read(key, &limits)),
        })
        .collect();
    let mut ranked = order(&candidates, &place.rules.versioning).files;
    // One that a reviewer chose stands for its series.
    ranked.sort_by_key(|r| !current[r.index].pinned);
    let mut seen = HashSet::new();
    let paths = ranked.iter().map(|r| &current[r.index].path);
    let first = paths.filter(|p| seen.insert(series(place, config, home, p)));
    first.take(MAX_CURRENT).cloned().collect()
}

/// Every comment of a library, each with its state in the newest file.
///
/// # Errors
/// Only when stopped. What cannot be read is listed in the answer.
pub fn gather(
    place: &Place,
    config: &Config,
    pins: &BTreeMap<String, String>,
    dates: &Dates,
    wanted: &Wanted,
    stop: &dyn Fn() -> bool,
) -> Answer<Found> {
    let mut found = Found::default();
    let mut homes: BTreeMap<String, (Home, Documents)> = BTreeMap::new();
    let mut seen = HashSet::new();
    let start = wanted.folder.clone().or_else(|| wanted.system.clone());
    let mut folders = vec![start.unwrap_or_default()];
    while let Some(folder) = folders.pop() {
        if stop() {
            return Err(Failure::new("cancelled"));
        }
        if place.rules.follow_links
            && !folder.is_empty()
            && let Ok(Ok(real)) = place.resolve(&folder).map(|p| p.canonicalize())
            && !seen.insert(real)
        {
            continue;
        }
        let own = home(place, &format!("{folder}/x"));
        let own = if folder.is_empty() {
            home(place, "x")
        } else {
            own
        };
        let listing = match list(place, &folder, config, pins, dates) {
            Ok(listing) => listing,
            Err(failure) => {
                found.unread.push((folder, failure));
                continue;
            }
        };
        let of_home = homes
            .entry(own.folder.clone())
            .or_insert_with(|| (own, Documents::default()));
        for entry in listing["entries"].as_array().into_iter().flatten() {
            let path = entry["path"].as_str().unwrap_or_default().to_owned();
            match entry["kind"].as_str() {
                // A file opened on its own has only its own folder.
                Some("system" | "folder") if !place.id.starts_with(LOOSE) => folders.push(path),
                Some("document") => {
                    if entry["version"]["current"] == true {
                        of_home.1.current.push(Current {
                            path: path.clone(),
                            size: entry["size"].as_u64().unwrap_or_default(),
                            modified: entry["modified"].as_i64(),
                            cloud_only: entry["cloudOnly"] == true,
                            pinned: entry["version"]["pinned"] == true,
                        });
                    }
                    of_home.1.all.insert(path);
                }
                _ => {}
            }
        }
    }
    let type_fits = |home: &Home| {
        let wanted = wanted.document_type.as_deref();
        wanted.is_none_or(|w| home.document_type.as_deref() == Some(w) || home.label == w)
    };
    for (home, documents) in homes.into_values() {
        let other = wanted.only && wanted.folder.as_ref() != Some(&home.folder);
        if other || !type_fits(&home) {
            continue;
        }
        let path = home.folder.clone();
        let file = format!("{path}/{COMMENTS_FILE}");
        let file = file.trim_start_matches('/').to_owned();
        match home.path(place).and_then(|p| load(&p)) {
            Ok(None) => {}
            Ok(Some(store)) => {
                found.files += 1;
                let current = newest(place, config, dates, &home, &documents.current);
                let resolved =
                    resolve_all(place, config, &home, &documents, &current, store, stop)?;
                found.comments.extend(resolved);
            }
            Err(failure) => found.unread.push((file, failure)),
        }
    }
    found.comments.sort_by(|a, b| {
        let key = |s: &Shared| (s.system.clone(), s.document_type.clone());
        let status = |s: &Shared| s.comment.status as u8;
        (key(a), status(a), &a.comment.id).cmp(&(key(b), status(b), &b.comment.id))
    });
    Ok(found)
}

fn open(
    place: &Place,
    limits: &Limits,
    relative: &str,
    stop: &dyn Fn() -> bool,
) -> Option<Document> {
    let path = place.resolve(relative).ok()?;
    // Reading a file that is only in the cloud would download it.
    if is_cloud_only(&path.metadata().ok()?) {
        return None;
    }
    let mut go_on = |_: u64| if stop() { Flow::Stop } else { Flow::Continue };
    let document = Document::open(&path, limits, &mut go_on).ok()??;
    // A damaged file can still be looked at as far as it goes.
    let _ = document.build_index(&mut go_on);
    Some(document)
}

fn resolve_all(
    place: &Place,
    config: &Config,
    home: &Home,
    documents: &Documents,
    current: &[String],
    store: Store,
    stop: &dyn Fn() -> bool,
) -> Answer<Vec<Shared>> {
    let limits = config.limits();
    // For each comment the files to look in, best first.
    let below = |name: &str| {
        format!("{}/{name}", home.folder)
            .trim_start_matches('/')
            .to_owned()
    };
    let mut in_file: Vec<(String, Vec<usize>)> = Vec::new();
    let mut out: Vec<Shared> = Vec::with_capacity(store.comments.len());
    let of = |path: &str| series(place, config, home, path);
    let all_series: Vec<_> = current.iter().map(|p| of(p)).collect();
    for (i, comment) in store.comments.into_iter().enumerate() {
        let last = comment.seen_in.last().map(|s| below(&s.file));
        // The newest version of what it was made on, also when it is not found
        // there. An older version must not hide that.
        let own = last.as_deref().map(of);
        let own = own.and_then(|own| all_series.iter().position(|s| *s == own));
        let last = last.filter(|p| documents.all.contains(p));
        let files = match (last, own) {
            (Some(last), _) if home.mixed || current.is_empty() => vec![last],
            (_, Some(own)) => vec![current[own].clone()],
            _ => current.to_vec(),
        };
        let first = files.first().cloned().unwrap_or_default();
        for file in files {
            match in_file.iter_mut().find(|(f, _)| *f == file) {
                Some((_, comments)) => comments.push(i),
                None => in_file.push((file, vec![i])),
            }
        }
        out.push(Shared {
            system: home.system.clone(),
            document_type: home.label.clone(),
            file: home.name_of(&first).to_owned(),
            state: None,
            address: String::new(),
            comment,
        });
    }
    for (file, comments) in in_file {
        if stop() {
            return Err(Failure::new("cancelled"));
        }
        let Some(document) = open(place, &limits, &file, stop) else {
            continue;
        };
        let mut finder = Finder::new(&document);
        for i in comments {
            let one = &mut out[i];
            // Found in the newest file of one series is enough.
            if one.state.is_some_and(|s| s != State::Orphaned) {
                continue;
            }
            let comment = &one.comment;
            let found = finder.resolve(&comment.anchor, comment.fingerprint.as_deref());
            if let Ok(found) = found
                && (one.state.is_none() || found.state != State::Orphaned)
            {
                one.state = Some(found.state);
                one.address = pointer(&found.way);
                one.file = home.name_of(&file).to_owned();
            }
        }
    }
    Ok(out)
}

/// The same for the command line, which has no window and no pinned files.
pub fn of_library(library: &Library, config: &Config, wanted: &Wanted) -> Answer<Found> {
    let place = Place::open(library);
    let (pins, dates) = (BTreeMap::new(), Dates::default());
    gather(&place, config, &pins, &dates, wanted, &|| false)
}

/// What was found out about the comments of an open file, so that a small
/// change does not read the whole file again. By the id of the comment.
#[derive(Default)]
pub struct Resolutions(HashMap<String, (Comment, Here)>);

/// Where a comment is in the open file.
#[derive(Debug, Clone)]
pub struct Here {
    /// `None` when the file could not be read far enough to say.
    pub state: Option<State>,
    pub address: String,
    pub line: u64,
    pub now: Option<String>,
}

impl Resolutions {
    /// Where each comment is, in the same order.
    pub fn of(&mut self, document: &SharedDocument, comments: &[Comment]) -> Vec<Here> {
        let document = Arc::clone(document);
        let mut finder = Finder::new(&document);
        let mut kept = HashMap::new();
        let mut out = Vec::with_capacity(comments.len());
        for comment in comments {
            let known = self.0.remove(&comment.id).filter(|(old, _)| {
                old.anchor == comment.anchor && old.fingerprint == comment.fingerprint
            });
            let here = known.map(|(_, here)| here).unwrap_or_else(|| {
                let found = finder.resolve(&comment.anchor, comment.fingerprint.as_deref());
                match found {
                    Ok(found) => Here {
                        state: Some(found.state),
                        address: pointer(&found.way),
                        line: found.way.last().map_or(0, |(_, n)| n.at.line),
                        now: found.now,
                    },
                    Err(_) => Here {
                        state: None,
                        address: String::new(),
                        line: 0,
                        now: None,
                    },
                }
            });
            out.push(here.clone());
            kept.insert(comment.id.clone(), (comment.clone(), here));
        }
        self.0 = kept;
        out
    }
}
