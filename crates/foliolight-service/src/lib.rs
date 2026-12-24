// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Everything the window can ask for, as one function: a command name and
//! JSON in, JSON out. The app and the test bridge both call it, so tests of
//! the interface exercise the real code.

mod builder;
pub mod comment_calls;
pub mod comments;
mod comparing;
mod exports;
mod failure;
pub mod folders;
pub mod hashes;
mod host;
mod images;
pub mod inspect;
pub mod libraries;
mod lookup;
mod others;
mod pack_calls;
pub mod packs;
mod provided;
mod review;
mod seeking;
mod session;
pub mod shelf;
mod tables;
pub mod updates;
pub mod verify;
mod viewing;

pub use failure::{Answer, Failure};
pub use folders::Folders;
pub use host::Host;

use foliolight_core::config::{self, Library, Loaded, UnknownTypes};
use foliolight_core::document::{Document, Node, Shared};
use foliolight_core::launch::{Link, Verdict, classify, classify_link};
use foliolight_core::pack::Shelf;
use libraries::{Dates, LOOSE, Place, pin_key};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use session::{Session, at, node, node_with_hint};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const MAX_PAGE: usize = 1000;
const PAGE_TIME: Duration = Duration::from_secs(2);
const LINE_WIDTH: usize = 2000;
const MAX_HITS: usize = 1000;
/// Most of a Markdown file that is drawn.
const MARKDOWN: usize = 512 * 1024;

struct State {
    settings: Loaded,
    places: HashMap<String, Arc<Place>>,
    /// Pinned files, as `library/path`.
    pins: BTreeMap<String, String>,
    sessions: HashMap<u64, Arc<Session>>,
    /// File types the user agreed to open since the app started.
    agreed: HashSet<String>,
    save_problem: bool,
    /// Every view in use, and the packs from outside among what made it.
    shelf: Option<(Arc<Shelf>, Arc<shelf::Outside>)>,
    /// Counts what makes the shelf out of date, also while it is being built.
    shelf_changes: u64,
    /// A pack that was shown and may be installed.
    candidate: Option<pack_calls::Candidate>,
    /// Exports being written, and the last ones finished.
    exports: HashMap<u64, Arc<exports::Job>>,
    /// An export the user still has to agree to.
    pending: Option<exports::Pending>,
    /// Where the last export went, until the app closes.
    export_folder: Option<PathBuf>,
    /// The check of new files under way or last finished.
    review: Option<Arc<review::Job>>,
}

impl State {
    fn forget_shelf(&mut self) {
        self.shelf = None;
        self.shelf_changes += 1;
    }
}

pub struct Service {
    host: Arc<dyn Host>,
    folders: Folders,
    state: Mutex<State>,
    dates: Arc<Dates>,
    /// Held while a comments file is changed.
    writing: Mutex<()>,
    /// Held while the list of views is made.
    shelf_turn: Mutex<()>,
    /// What the last update check found. Held while one runs, so that two never
    /// ask at once.
    updating: Mutex<updates::Kept>,
    updates: String,
    next: AtomicU64,
}

fn read<T: DeserializeOwned>(args: Value) -> Answer<T> {
    serde_json::from_value(args).map_err(|e| Failure::with("bad-request", e.to_string()))
}

/// Without the `\\\\?\\` that Windows puts before a full path, which many
/// programs cannot open. Paths that only work with it keep it.
pub fn plain_path(path: PathBuf) -> PathBuf {
    let plain = path.to_str().and_then(|text| {
        let rest = text.strip_prefix(r"\\?\")?;
        let plain = match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => {
                let mut start = rest.chars();
                let is_drive = start.next().is_some_and(|c| c.is_ascii_alphabetic())
                    && start.as_str().starts_with(r":\");
                is_drive.then(|| rest.to_owned())?
            }
        };
        (plain.encode_utf16().count() < 260).then_some(plain)
    });
    plain.map_or(path, PathBuf::from)
}

/// The nodes on the way to a place, so the outline can open down to it.
fn way(document: &Document, steps: &[(u64, Node)]) -> Value {
    let mut address = String::new();
    let mut found = Vec::new();
    for (index, step) in steps {
        if !step.step.is_empty() {
            address = format!("{address}/{}", step.step);
        }
        found.push(
            json!({"address": address, "index": index, "node": node_with_hint(document, step)}),
        );
    }
    json!(found)
}

impl Service {
    pub fn new(host: Arc<dyn Host>, folders: Folders) -> Self {
        let settings = folders.load();
        let pins = folders
            .readable()
            .map(libraries::read_pins)
            .unwrap_or_default();
        Self {
            host,
            folders,
            state: Mutex::new(State {
                settings,
                places: HashMap::new(),
                pins,
                sessions: HashMap::new(),
                agreed: HashSet::new(),
                save_problem: false,
                shelf: None,
                shelf_changes: 0,
                candidate: None,
                exports: HashMap::new(),
                pending: None,
                export_folder: None,
                review: None,
            }),
            dates: Arc::default(),
            writing: Mutex::default(),
            shelf_turn: Mutex::default(),
            updating: Mutex::default(),
            updates: updates::LATEST.to_owned(),
            next: AtomicU64::new(1),
        }
    }

    /// Ask another address about updates, for tests.
    #[must_use]
    pub fn with_updates_at(mut self, address: String) -> Self {
        self.updates = address;
        self
    }

    fn update_check(&self, args: &Now) -> Value {
        let mut last = self.updating.lock().unwrap_or_else(PoisonError::into_inner);
        let config = self.state().settings.config.clone();
        updates::check(
            &config,
            self.folders.data.as_deref(),
            &mut last,
            &self.updates,
            args.now,
        )
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Answer one request. May take a while, so call it off the main thread.
    pub fn call(&self, command: &str, args: Value) -> Answer<Value> {
        match command {
            "state" => Ok(self.describe()),
            "changeSettings" => self.change_settings(&read(args)?),
            "updateCheck" => Ok(self.update_check(&read(args)?)),
            "updatePage" => {
                self.host.open_page(updates::PAGE)?;
                Ok(Value::Null)
            }
            "chooseLibrary" => self.choose_library(),
            "removeLibrary" => self.remove_library(&read::<InLibrary>(args)?.library),
            "renameLibrary" => self.rename_library(&read(args)?),
            "list" => self.list(&read(args)?),
            "pin" => self.pin(&read(args)?),
            "mapFolder" => self.map_folder(&read(args)?),
            "open" => self.open(read(args)?),
            "chooseFile" => self.choose_file(),
            "status" => Ok(self.session(&args)?.status()),
            "cancel" => {
                self.session(&args)?.cancel();
                Ok(Value::Null)
            }
            "close" => {
                let id = read::<OfSession>(args)?.session;
                if let Some(session) = self.state().sessions.remove(&id) {
                    session.close();
                }
                Ok(Value::Null)
            }
            "root" => Ok(node(&self.document(&args)?.root()?)),
            "children" => self.children(args),
            "find" => {
                let document = self.document(&args)?;
                Ok(way(
                    &document,
                    &document.find_way(&read::<Address>(args)?.address)?,
                ))
            }
            "locate" => {
                let document = self.document(&args)?;
                let place: Spot = read(args)?;
                Ok(way(&document, &document.locate(place.offset, place.line)?))
            }
            "value" => self.value(args),
            "lines" => self.lines(args),
            "search" => {
                let session = self.session(&args)?;
                session.search(&read::<Query>(args)?.query, MAX_HITS)
            }
            "stopSearch" => {
                self.session(&args)?.stop_search();
                Ok(Value::Null)
            }
            "compareHash" => {
                let session = self.session(&args)?;
                let text = read::<Text>(args)?.text;
                hashes::compare(&text, session.sha256().as_deref(), &|bits| {
                    session.digest(bits)
                })
            }
            "folderHashes" => {
                let session = self.session(&args)?;
                match session.sha256() {
                    Some(sha256) => Ok(json!(session.listed(&sha256)?)),
                    None => Ok(json!({"result": "waiting"})),
                }
            }
            "image" => self.image(&read(args)?),
            "markdown" => self.markdown(&read(args)?),
            "link" => self.link(args),
            "lookup" => {
                let session = self.session(&args)?;
                let document = self.document(&args)?;
                let args: Lookup = read(args)?;
                lookup::remembered(&session.lookups, &document, &args.id, args.asked)
            }
            "otherTypes" | "otherFile" | "otherItem" => self.other_call(command, args),
            "openOutside" => self.open_outside(&read(args)?),
            "inArchive" => {
                let args: InLibrary = read(args)?;
                let location = self.place(&args.library)?.locate(&args.path)?;
                Ok(location.inside.is_some().into())
            }
            "reveal" => {
                let args: InLibrary = read(args)?;
                let location = self.place(&args.library)?.locate(&args.path)?;
                self.host.reveal(&location.file)?;
                Ok(Value::Null)
            }
            "draft" | "draftShow" | "draftFields" | "draftSave" | "draftExport" | "ownViews"
            | "removeView" => self.builder_call(command, args),
            "packs" | "packLook" | "packInstall" | "packRemove" | "packFolderAdd"
            | "packFolderRemove" => self.pack_call(command, args),
            "views" | "bindView" | "view" | "rows" | "values" | "chart" | "dashboard"
            | "record" | "section" | "structure" | "shownAt" => self.view_call(command, args),
            "reviewPending" | "reviewStart" | "reviewStatus" | "reviewCancel" | "reviewDecide"
            | "reviewConfirm" | "reviewSkip" => self.review_call(command, args),
            "compare" | "compareRecord" => self.compare_call(command, args),
            "export" | "exportAnyway" | "exportStatus" | "exportCancel" | "exportReveal" => {
                self.export_call(command, args)
            }
            "comments" | "commentStart" | "commentAdd" | "commentEdit" | "commentConfirm"
            | "commentMove" | "commentDelete" | "commentExport" => self.comment_call(command, args),
            _ => Err(Failure::with("unknown-command", command)),
        }
    }

    pub(crate) fn forget_shelf(&self) {
        self.state().forget_shelf();
    }

    fn describe(&self) -> Value {
        let state = self.state();
        let settings = &state.settings;
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "platform": std::env::consts::OS,
            "settings": settings.config,
            "locked": settings.locked,
            "problems": settings.problems,
            "portable": self.folders.portable,
            "readOnly": self.folders.read_only,
            "settingsSaved": self.folders.data.is_some() && !state.save_problem,
        })
    }

    /// Change the settings and save them. If they cannot be saved they still
    /// apply until the app closes, and `state` says so.
    fn store(&self, state: &mut State, config: config::Config) {
        state.settings.config = config;
        state.forget_shelf();
        // Files opened on their own are not in the settings, so keep those.
        state.places.retain(|id, _| id.starts_with(LOOSE));
        if let Some(data) = &self.folders.data {
            let saved = config::save(data, &state.settings.config, &state.settings.locked);
            state.save_problem = saved.is_err();
        }
    }

    fn change_settings(&self, changes: &Map<String, Value>) -> Answer<Value> {
        // Libraries and packs hold paths, which never come from the window.
        let has_paths = |k: &String| k == "libraries" || k.starts_with("packs");
        if changes.keys().any(has_paths) {
            return Err(Failure::new("setting-refused"));
        }
        let mut state = self.state();
        let changed = config::change(&state.settings, changes)
            .map_err(|names| Failure::with("setting-refused", names.join(", ")))?;
        self.store(&mut state, changed);
        drop(state);
        Ok(self.describe())
    }

    fn choose_library(&self) -> Answer<Value> {
        let Some(folder) = self.host.choose_folder() else {
            return Ok(Value::Null);
        };
        let mut state = self.state();
        let mut config = state.settings.config.clone();
        if let Some(known) = config.libraries.iter().find(|l| l.path == folder) {
            return Ok(json!({"library": known.id, "added": false}));
        }
        let library = libraries::describe(folder, &config.libraries)?;
        let id = library.id.clone();
        config.libraries.push(library);
        self.store(&mut state, config);
        Ok(json!({"library": id, "added": true}))
    }

    /// Forget a library. Its files are not touched.
    fn remove_library(&self, id: &str) -> Answer<Value> {
        let mut state = self.state();
        let mut config = state.settings.config.clone();
        let pins = state.pins.len();
        libraries::forget_in(&mut config, &mut state.pins, id);
        self.store(&mut state, config);
        if state.pins.len() != pins && !state.save_problem {
            self.save_pins(&mut state);
        }
        Ok(Value::Null)
    }

    fn with_library(&self, id: &str, change: impl FnOnce(&mut Library)) -> Answer<Value> {
        let mut state = self.state();
        let mut config = state.settings.config.clone();
        let library = config.libraries.iter_mut().find(|l| l.id == id);
        change(library.ok_or_else(|| Failure::new("no-library"))?);
        self.store(&mut state, config);
        Ok(Value::Null)
    }

    fn rename_library(&self, args: &Rename) -> Answer<Value> {
        let name = args.name.trim();
        if name.is_empty() || name.chars().count() > 100 {
            return Err(Failure::new("setting-refused"));
        }
        self.with_library(&args.library, |l| l.name = name.to_owned())
    }

    fn place(&self, id: &str) -> Answer<Arc<Place>> {
        let library = {
            let state = self.state();
            if let Some(place) = state.places.get(id) {
                return Ok(Arc::clone(place));
            }
            let libraries = &state.settings.config.libraries;
            let found = libraries.iter().find(|l| l.id == id).cloned();
            found.ok_or_else(|| Failure::new("no-library"))?
        };
        // Not while holding the lock: a network share may be slow.
        let place = Arc::new(Place::open(&library));
        self.state()
            .places
            .insert(id.to_owned(), Arc::clone(&place));
        Ok(place)
    }

    fn list(&self, args: &InLibrary) -> Answer<Value> {
        if args.path.is_empty() && !args.library.starts_with(LOOSE) {
            // The top is listed on refresh, so read the rules again too.
            self.state().places.remove(&args.library);
        }
        let place = self.place(&args.library)?;
        let (config, pins) = {
            let state = self.state();
            (state.settings.config.clone(), state.pins.clone())
        };
        let mut listing = libraries::list(&place, &args.path, &config, &pins, &self.dates)?;
        listing["problems"] = place
            .problems
            .iter()
            .map(|p| json!({"at": p.pointer, "message": p.message}))
            .collect();
        Ok(listing)
    }

    fn save_pins(&self, state: &mut State) {
        if let Some(data) = &self.folders.data {
            state.save_problem = libraries::write_pins(data, &state.pins).is_err();
        }
    }

    /// Choose which version counts as current. One file per folder and view.
    fn pin(&self, args: &Pin) -> Answer<Value> {
        let place = self.place(&args.library)?;
        place.resolve(&args.path)?;
        let mut state = self.state();
        let config = &state.settings.config;
        let view = |path: &str| libraries::binding(config, &place, path).map(|b| &b.schema);
        let folder = |path: &str| path.rsplit_once('/').map_or("", |p| p.0).to_owned();
        let prefix = pin_key(&args.library, "");
        let same_group =
            |path: &str| folder(path) == folder(&args.path) && view(path) == view(&args.path);
        let kept: BTreeMap<String, String> = state
            .pins
            .iter()
            .filter(|(key, _)| !key.strip_prefix(&prefix).is_some_and(same_group))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        state.pins = kept;
        if args.pinned {
            let key = pin_key(&args.library, &args.path);
            state.pins.insert(key, "current".into());
        }
        self.save_pins(&mut state);
        Ok(Value::Null)
    }

    /// Say what kind of documents a folder holds. Saved in the app only.
    fn map_folder(&self, args: &MapFolder) -> Answer<Value> {
        let place = self.place(&args.library)?;
        place.resolve(&args.path)?;
        let (_, inside) = place.split(&args.path);
        let name = args.document_type.trim();
        if inside.is_empty() || name.is_empty() || name.chars().count() > 60 {
            return Err(Failure::new("setting-refused"));
        }
        // `[x]` keeps characters that mean something in a pattern plain.
        let mut glob = String::new();
        for c in inside.chars() {
            if matches!(c, '*' | '?' | '[' | ']' | '{' | '}') {
                glob.extend(['[', c, ']']);
            } else {
                glob.push(c);
            }
        }
        let rule = json!({"type": name, "match": {"glob": [glob]}});
        self.with_library(&args.library, |library| {
            let types = library.rules.entry("documentTypes");
            if let Some(types) = types.or_insert_with(|| json!([])).as_array_mut() {
                types.retain(|t| t["match"] != rule["match"]);
                types.insert(0, rule);
            }
        })
    }

    fn open(&self, args: Open) -> Answer<Value> {
        let place = self.place(&args.library)?;
        let location = place.locate(&args.path)?;
        let meta = std::fs::metadata(&location.file)?;
        if !meta.is_file() {
            return Err(Failure::new("not-a-file"));
        }
        if foliolight_core::library::is_cloud_only(&meta) && !args.download {
            return Err(Failure::new("cloud-only"));
        }
        let limits = self.state().settings.config.limits();
        let id = self.next.fetch_add(1, Relaxed);
        let session = Session::start(id, args.library, args.path, location, limits)?;
        let status = session.status();
        self.state().sessions.insert(id, session);
        Ok(status)
    }

    /// Let the user pick one file, without adding a library. The answer is
    /// where it is, for the window to open like any other.
    fn choose_file(&self) -> Answer<Value> {
        let Some(path) = self.host.choose_file() else {
            return Ok(Value::Null);
        };
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(Failure::new("not-a-file"));
        };
        let mut library = libraries::describe(folder.to_path_buf(), &[])?;
        library.use_library_file = false;
        let mut state = self.state();
        let known = state
            .places
            .iter()
            .find(|(id, place)| id.starts_with(LOOSE) && place.root == library.path)
            .map(|(id, _)| id.clone());
        let id = known.unwrap_or_else(|| {
            library.id = format!("{LOOSE}{}", self.next.fetch_add(1, Relaxed));
            let place = Arc::new(Place::open(&library));
            state.places.insert(library.id.clone(), place);
            library.id
        });
        Ok(json!({"library": id, "path": name.to_string_lossy()}))
    }

    fn session(&self, args: &Value) -> Answer<Arc<Session>> {
        let id = args.get("session").and_then(Value::as_u64);
        let id = id.ok_or_else(|| Failure::with("bad-request", "no session"))?;
        let session = self.state().sessions.get(&id).cloned();
        session.ok_or_else(|| Failure::new("closed"))
    }

    fn document(&self, args: &Value) -> Answer<Shared> {
        self.session(args)?.document()
    }

    fn children(&self, args: Value) -> Answer<Value> {
        let document = self.document(&args)?;
        let args: Children = read(args)?;
        let count = args.count.min(MAX_PAGE);
        let page = document.children(at(args.id, args.line), args.first, count, PAGE_TIME)?;
        Ok(json!({
            "items": page.items.iter().map(|n| node_with_hint(&document, n)).collect::<Vec<_>>(),
            "partial": page.partial,
            "damaged": page.damage.is_some(),
        }))
    }

    /// The whole text of one value, or a small subtree as JSON.
    fn value(&self, args: Value) -> Answer<Value> {
        let document = self.document(&args)?;
        let args: Children = read(args)?;
        let tree = document.tree(at(args.id, args.line))?;
        let tree = tree.ok_or_else(|| Failure::new("too-large"))?;
        let json = tree.is_container().then(|| tree.to_json());
        Ok(json!({ "text": tree.scalar(), "json": json }))
    }

    fn lines(&self, args: Value) -> Answer<Value> {
        let document = self.document(&args)?;
        let args: Lines = read(args)?;
        let lines = document.source_lines(args.first, args.count.min(MAX_PAGE), LINE_WIDTH)?;
        let lines: Vec<Value> = lines
            .iter()
            .map(|l| json!({"number": l.number, "text": l.text, "shortened": l.shortened}))
            .collect();
        Ok(json!({ "total": document.line_count()?, "lines": lines }))
    }

    fn image(&self, args: &InLibrary) -> Answer<Value> {
        let location = self.place(&args.library)?.locate(&args.path)?;
        let most = u64::from(self.state().settings.config.limits.max_attachment_mb) * 1024 * 1024;
        if location.inside.is_some() {
            let limits = foliolight_core::Limits {
                max_file_bytes: most,
                ..foliolight_core::Limits::default()
            };
            return match location.unpacked(&limits) {
                Err(failure) if failure.code == "too-large" => {
                    Err(Failure::new("attachment-too-large"))
                }
                bytes => images::show(&bytes?.unwrap_or_default(), None),
            };
        }
        let path = location.file;
        let meta = std::fs::metadata(&path)?;
        if !meta.is_file() {
            return Err(Failure::new("not-a-file"));
        }
        if meta.len() > most {
            return Err(Failure::new("attachment-too-large"));
        }
        images::show(&std::fs::read(path)?, None)
    }

    /// The text of a Markdown file, for the window to draw. A long one is cut.
    fn markdown(&self, args: &InLibrary) -> Answer<Value> {
        let name = args.path.to_ascii_lowercase();
        if ![".md", ".markdown"].iter().any(|end| name.ends_with(end)) {
            return Err(Failure::new("not-markdown"));
        }
        let location = self.place(&args.library)?.locate(&args.path)?;
        let mut bytes = if location.inside.is_some() {
            let most = u64::from(self.state().settings.config.limits.max_attachment_mb);
            let limits = foliolight_core::Limits {
                max_file_bytes: most * 1024 * 1024,
                ..foliolight_core::Limits::default()
            };
            match location.unpacked(&limits) {
                Err(failure) if failure.code == "too-large" => {
                    return Err(Failure::new("attachment-too-large"));
                }
                bytes => bytes?.unwrap_or_default(),
            }
        } else {
            let path = location.file;
            let meta = std::fs::metadata(&path)?;
            if !meta.is_file() {
                return Err(Failure::new("not-a-file"));
            }
            if foliolight_core::library::is_cloud_only(&meta) {
                return Err(Failure::new("cloud-only"));
            }
            let mut start = Vec::new();
            let file = std::fs::File::open(path)?;
            file.take(MARKDOWN as u64 + 1).read_to_end(&mut start)?;
            start
        };
        let shortened = bytes.len() > MARKDOWN;
        if shortened {
            bytes.truncate(MARKDOWN);
            // The cut can fall inside a character.
            if let Err(split) = std::str::from_utf8(&bytes)
                && split.error_len().is_none()
            {
                bytes.truncate(split.valid_up_to());
            }
        }
        let text = String::from_utf8_lossy(&bytes);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        Ok(json!({"text": text, "shortened": shortened}))
    }

    /// Say what a link in a document is. Nothing is touched unless the link
    /// stays inside the library.
    fn link(&self, args: Value) -> Answer<Value> {
        let session = self.session(&args)?;
        let href = read::<Href>(args)?.href;
        let folder = session.relative.rsplit_once('/').map_or("", |p| p.0);
        Ok(match classify_link(&href, folder) {
            Link::Web(url) => json!({"kind": "web", "url": url}),
            Link::Fragment(id) => json!({"kind": "fragment", "id": id}),
            Link::Inert => json!({"kind": "text"}),
            Link::Local(path) => {
                let place = self.place(&session.library)?;
                let resolved = place.locate(&path).and_then(|l| l.exists());
                json!({
                    "kind": "local",
                    "library": session.library,
                    "path": path,
                    "problem": resolved.err().map(|e| e.code),
                })
            }
        })
    }

    /// Hand a file to its default application. The first answer says what
    /// will happen, so the window can ask the user first.
    fn open_outside(&self, args: &OpenOutside) -> Answer<Value> {
        let location = self.place(&args.library)?.locate(&args.path)?;
        if location.inside.is_some() {
            // It would have to be written to disk first.
            return Err(Failure::new("inside-archive"));
        }
        let path = location.file;
        if !std::fs::metadata(&path)?.is_file() {
            return Err(Failure::new("not-a-file"));
        }
        // Judge the real name, which a short Windows name or a link can hide,
        // and open that same file. The name asked for is judged as well.
        let real = plain_path(path.canonicalize()?);
        let name = real.file_name().unwrap_or_default().to_string_lossy();
        let asked = path.file_name().unwrap_or_default().to_string_lossy();
        let extension = name.rsplit_once('.').map(|(_, e)| e.to_lowercase());
        let extension = extension.unwrap_or_default();
        let mut state = self.state();
        let launch = &state.settings.config.links.launch;
        let blocks_unknown = launch.unknown_types == UnknownTypes::Block;
        let mut verdict = classify(&name, &launch.allow_extensions);
        if classify(&asked, &launch.allow_extensions) == Verdict::Blocked {
            verdict = Verdict::Blocked;
        }
        let ask = match verdict {
            Verdict::Blocked => return Err(Failure::with("launch-blocked", extension)),
            Verdict::Unknown if blocks_unknown => {
                return Err(Failure::with("launch-blocked-by-setting", extension));
            }
            Verdict::Unknown => Some("unknown-type"),
            Verdict::Allowed if state.agreed.contains(&extension) => None,
            Verdict::Allowed => Some("first-time"),
        };
        if let Some(ask) = ask {
            if !args.confirmed {
                return Ok(json!({"ask": ask, "path": real, "extension": extension}));
            }
            if ask == "first-time" {
                state.agreed.insert(extension);
            }
        }
        drop(state);
        self.host.open(&real)?;
        Ok(json!({"opened": true}))
    }
}

#[derive(Deserialize)]
struct InLibrary {
    library: String,
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
struct Now {
    /// The user asked for it, so it does not wait for its time.
    now: bool,
}

#[derive(Deserialize)]
struct OfSession {
    session: u64,
}

#[derive(Deserialize)]
struct Rename {
    library: String,
    name: String,
}

#[derive(Deserialize)]
struct Pin {
    library: String,
    path: String,
    pinned: bool,
}

#[derive(Deserialize)]
struct MapFolder {
    library: String,
    path: String,
    #[serde(rename = "type")]
    document_type: String,
}

#[derive(Deserialize)]
struct Open {
    library: String,
    path: String,
    /// The user agreed that the sync client downloads a cloud-only file.
    #[serde(default)]
    download: bool,
}

#[derive(Deserialize)]
struct OpenOutside {
    library: String,
    path: String,
    #[serde(default)]
    confirmed: bool,
}

#[derive(Deserialize)]
struct Children {
    id: u64,
    line: u64,
    #[serde(default)]
    first: u64,
    #[serde(default)]
    count: usize,
}

#[derive(Deserialize)]
struct Address {
    address: String,
}

#[derive(Deserialize)]
struct Spot {
    offset: u64,
    line: u64,
}

#[derive(Deserialize)]
struct Lines {
    first: u64,
    count: usize,
}

#[derive(Deserialize)]
struct Query {
    query: String,
}

#[derive(Deserialize)]
struct Text {
    text: String,
}

#[derive(Deserialize)]
struct Href {
    href: String,
}

#[derive(Deserialize)]
struct Lookup {
    id: String,
    #[serde(default)]
    asked: bool,
}
