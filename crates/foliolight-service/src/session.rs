// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! An open file. Opening, checking to the end and hashing run on their own
//! thread, so the first page never waits for them.

use crate::builder::{DRAFT, PLAIN, on_its_own};
use crate::comments::Resolutions;
use crate::comparing::Comparisons;
use crate::failure::{Answer, Failure};
use crate::hashes;
use crate::libraries::Location;
use crate::lookup::Lookups;
use crate::provided::Provided;
use crate::tables::Records;
use foliolight_core::Limits;
use foliolight_core::dataset::Definition;
use foliolight_core::document::{
    Document, Format, Node, NodeRef, Notice, Shared, extension_format,
};
use foliolight_core::oscal::{self, Oscal};
use foliolight_core::pack::Shelf;
use foliolight_core::parsers::node::{Flow, Kind};
use foliolight_core::source::{Source, Stamp, hash_file, stamp};
use foliolight_core::view::{self, Dataset};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

/// Most files are ready well within this, so one request is enough.
pub const FIRST_WAIT: Duration = Duration::from_millis(400);
const HINT_TIME: Duration = Duration::from_millis(5);

#[derive(Default)]
struct State {
    document: Option<Shared>,
    oscal: Option<Oscal>,
    /// The file cannot be shown at all.
    failure: Option<Failure>,
    /// The file is damaged further on. What came before is readable.
    damage: Option<Failure>,
    sha256: Option<String>,
    finished: bool,
}

pub struct Session {
    pub id: u64,
    pub library: String,
    /// Path inside the library.
    pub relative: String,
    pub location: Location,
    /// Set for a file inside an archive, whose content is kept in memory.
    unpacked: OnceLock<Source>,
    pub opened: Stamp,
    state: Mutex<State>,
    changed: Condvar,
    progress: AtomicU64,
    cancelled: AtomicBool,
    /// The number of the newest search. Older ones stop.
    search: AtomicU64,
    /// Records read for views, by view and dataset.
    records: Mutex<HashMap<String, Arc<Records>>>,
    /// The view being made for this file.
    drafts: Mutex<VecDeque<Arc<Shelf>>>,
    /// The plain table of a CSV file, once it was asked for.
    plain: OnceLock<Option<Arc<Shelf>>>,
    /// The pack that came with the file, and the changes to packs and
    /// settings there had been when it was checked.
    pub provided: Mutex<Option<(u64, Option<Arc<Provided>>)>>,
    /// Comparisons with other files, the newest last.
    pub comparisons: Mutex<Comparisons>,
    /// Identifiers already searched for.
    pub lookups: Mutex<Lookups>,
    /// Where the comments are in this file.
    pub resolutions: Mutex<Resolutions>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Session {
    pub fn start(
        id: u64,
        library: String,
        relative: String,
        location: Location,
        limits: Limits,
    ) -> Answer<Arc<Self>> {
        let session = Arc::new(Self {
            id,
            library,
            relative,
            opened: stamp(&location.file)?,
            location,
            unpacked: OnceLock::new(),
            state: Mutex::default(),
            changed: Condvar::new(),
            progress: AtomicU64::new(0),
            cancelled: AtomicBool::new(false),
            search: AtomicU64::new(0),
            records: Mutex::default(),
            drafts: Mutex::default(),
            plain: OnceLock::new(),
            provided: Mutex::default(),
            comparisons: Mutex::default(),
            lookups: Mutex::default(),
            resolutions: Mutex::default(),
        });
        let worker = Arc::clone(&session);
        std::thread::Builder::new()
            .name("open-file".into())
            .spawn(move || worker.run(&limits))?;
        let state = lock(&session.state);
        let waiting = |s: &mut State| s.document.is_none() && s.failure.is_none() && !s.finished;
        drop(
            session
                .changed
                .wait_timeout_while(state, FIRST_WAIT, waiting)
                .unwrap_or_else(PoisonError::into_inner),
        );
        Ok(session)
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.state));
        self.changed.notify_all();
    }

    fn run(&self, limits: &Limits) {
        let mut progress = |read: u64| {
            self.progress.store(read, Relaxed);
            if self.is_cancelled() {
                Flow::Stop
            } else {
                Flow::Continue
            }
        };
        match self.read(limits, &mut progress) {
            Ok(Some(document)) => {
                let document = Arc::new(document);
                // A damaged file still opens, so an error here is not one.
                let oscal = oscal::identify(&document).ok().flatten();
                self.update(|s| {
                    s.document = Some(Arc::clone(&document));
                    s.oscal = oscal;
                });
                if let Err(error) = document.build_index(&mut progress) {
                    self.update(|s| s.damage = Some(error.into()));
                }
            }
            Ok(None) => {}
            Err(failure) => self.update(|s| s.failure = Some(failure)),
        }
        // The file as it is on disk, so it compares with published hashes.
        let stop = || self.is_cancelled();
        let hash = match (&self.location.inside, self.unpacked.get()) {
            (None, _) => hash_file(&self.location.file, &stop),
            (_, Some(source)) => source.sha256(&stop),
            // It could not be expanded, so there is nothing to compare.
            (_, None) => Ok(None),
        };
        self.update(|s| {
            s.sha256 = hash.ok().flatten();
            s.finished = true;
        });
    }

    fn read(
        &self,
        limits: &Limits,
        progress: &mut dyn FnMut(u64) -> Flow,
    ) -> Answer<Option<Document>> {
        let Some(inside) = &self.location.inside else {
            return Ok(Document::open(&self.location.file, limits, progress)?);
        };
        let bytes = self.location.downloaded(limits)?.unwrap_or_default();
        let source = self.unpacked.get_or_init(|| Source::from_bytes(bytes));
        let format = extension_format(Path::new(inside));
        let source = source.clone();
        Ok(Document::from_source(
            source,
            self.opened,
            format,
            limits,
            progress,
        )?)
    }

    /// The path in the library of the file that is on disk.
    pub fn on_disk(&self) -> &str {
        let inside = self.location.inside.as_ref();
        let end = inside.map_or(0, |i| i.len() + 1);
        &self.relative[..self.relative.len() - end]
    }

    /// A hash of the file, or of the content of a file inside an archive.
    pub fn digest(&self, bits: usize) -> Answer<String> {
        Ok(match self.unpacked.get() {
            Some(source) => hashes::hash_all(source.reader(), bits)?,
            None => hashes::hash(&self.location.file, bits)?,
        })
    }

    /// What a hash list beside the file says about it.
    pub fn listed(&self, sha256: &str) -> Answer<Option<Value>> {
        match &self.location.inside {
            Some(inside) => hashes::archive_list(&self.location.file, inside, sha256),
            None => Ok(hashes::folder_list(&self.location.file, sha256)?),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Relaxed)
    }

    /// Stop reading ahead. Pages can still be asked for.
    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    /// Stop everything that still runs for this file.
    pub fn close(&self) {
        self.cancel();
        self.stop_search();
        lock(&self.records).values().for_each(|r| r.stop());
        lock(&self.comparisons).stop();
    }

    /// The records of a dataset. Reading them starts with the first request.
    pub fn records(&self, key: String, definition: &Definition) -> Answer<Arc<Records>> {
        let document = self.document()?;
        let mut records = lock(&self.records);
        if let Some(known) = records.get(&key) {
            return Ok(Arc::clone(known));
        }
        let started = Records::start(document, definition.clone())?;
        records.insert(key, Arc::clone(&started));
        Ok(started)
    }

    pub fn draft(&self, id: &str) -> Option<Arc<Shelf>> {
        let drafts = lock(&self.drafts);
        drafts.iter().find(|d| d.get(id).is_some()).cloned()
    }

    /// The plain table of a CSV file. `None` for any other, for one without
    /// records, and for one that cannot be read.
    pub fn plain(&self) -> Option<Arc<Shelf>> {
        let document = self.document().ok()?;
        let made = || {
            let view = view::plain_table(&document, PLAIN).ok()??;
            Some(on_its_own(view))
        };
        self.plain.get_or_init(made).clone()
    }

    /// The last few are kept, because the window still shows an earlier one
    /// while it asks for the next.
    pub fn add_draft(&self, shelf: Arc<Shelf>) {
        let mut drafts = lock(&self.drafts);
        drafts.push_back(shelf);
        if drafts.len() > 4 {
            drafts.pop_front();
        }
    }

    /// The records for a draft. They are read again only when the draft reads
    /// them another way, not when a label changes. Those that the draft no
    /// longer uses are let go.
    pub fn draft_records(&self, all: &[Dataset], wanted: &Definition) -> Answer<Arc<Records>> {
        let key = |definition: &Definition| format!("{DRAFT}{definition:?}");
        let used: Vec<String> = all.iter().map(|d| key(&d.definition)).collect();
        lock(&self.records).retain(|name, records| {
            let keep = !name.starts_with(DRAFT) || used.contains(name);
            if !keep {
                records.stop();
            }
            keep
        });
        self.records(key(wanted), wanted)
    }

    pub fn document(&self) -> Answer<Shared> {
        let state = lock(&self.state);
        match (&state.document, &state.failure) {
            (Some(document), _) => Ok(Arc::clone(document)),
            (None, Some(failure)) => Err(failure.clone()),
            (None, None) if self.is_cancelled() => Err(Failure::new("cancelled")),
            (None, None) => Err(Failure::new("still-opening")),
        }
    }

    pub fn sha256(&self) -> Option<String> {
        lock(&self.state).sha256.clone()
    }

    /// The hash, once the whole file has been read. `None` if that fails.
    pub fn final_sha256(&self, stop: &dyn Fn() -> bool) -> Option<String> {
        let mut state = lock(&self.state);
        while !state.finished && !stop() {
            let waited = self.changed.wait_timeout(state, FIRST_WAIT);
            (state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        }
        state.sha256.clone()
    }

    pub fn status(&self) -> Value {
        let on_disk = stamp(&self.location.file).ok();
        let in_archive = self.location.inside.is_some();
        let state = lock(&self.state);
        let document = state.document.as_ref();
        let phase = if state.failure.is_some() {
            "failed"
        } else if document.is_none() {
            if self.is_cancelled() {
                "cancelled"
            } else {
                "opening"
            }
        } else if document.is_some_and(|d| d.is_indexed()) {
            "ready"
        } else if state.damage.is_some() {
            "damaged"
        } else if self.is_cancelled() {
            "partly-read"
        } else {
            "indexing"
        };
        json!({
            "session": self.id,
            "library": self.library,
            "path": self.relative,
            "name": self.location.shown().file_name().map(|n| n.to_string_lossy()),
            "size": self.unpacked.get().map_or(self.opened.size, Source::len),
            // The date of an archive is not the date of a file in it.
            "modified": self.opened.modified.filter(|_| !in_archive),
            "inArchive": in_archive,
            "phase": phase,
            "read": self.progress.load(Relaxed),
            "length": document.map(|d| d.len()),
            "format": document.map(|d| shown_format(d)),
            "oscal": state.oscal.as_ref().map(|o| json!({"title": o.title, "version": o.version})),
            "notices": document.map_or_else(Vec::new, |d| d.notices().map(notice).collect()),
            "failure": state.failure.as_ref().or(state.damage.as_ref()),
            "sha256": state.sha256,
            "finished": state.finished,
            "changedOnDisk": on_disk != Some(self.opened),
        })
    }

    /// Find text. A newer search stops this one.
    pub fn search(&self, query: &str, most: usize) -> Answer<Value> {
        let document = self.document()?;
        let number = self.search.fetch_add(1, Relaxed) + 1;
        let mut hits = Vec::new();
        let done = document.search(
            query,
            &mut |hit| {
                hits.push(json!({
                    "offset": hit.offset, "line": hit.line, "context": hit.context,
                    "from": hit.from, "length": hit.length,
                }));
                if hits.len() < most {
                    Flow::Continue
                } else {
                    Flow::Stop
                }
            },
            &mut |_| {
                if self.search.load(Relaxed) == number {
                    Flow::Continue
                } else {
                    Flow::Stop
                }
            },
        )?;
        if self.search.load(Relaxed) != number {
            return Err(Failure::new("cancelled"));
        }
        Ok(json!({ "hits": hits, "more": !done }))
    }

    pub fn stop_search(&self) {
        self.search.fetch_add(1, Relaxed);
    }
}

/// The name of a format, where a workbook is not what it was turned into.
pub fn shown_format(document: &Document) -> &'static str {
    if document.is_workbook() {
        "XLSX"
    } else {
        format_name(document.format)
    }
}

pub fn format_name(format: Format) -> &'static str {
    match format {
        Format::Json => "JSON",
        Format::Xml => "XML",
        Format::Yaml => "YAML",
        Format::Csv => "CSV",
    }
}

fn notice(notice: &Notice) -> Value {
    match notice {
        Notice::ExtensionDiffers => json!({"kind": "extension-differs"}),
        Notice::DuplicateKey { first_line, line } => {
            json!({"kind": "duplicate-key", "firstLine": first_line, "line": line})
        }
        Notice::MoreDocuments { line } => json!({"kind": "more-documents", "line": line}),
        Notice::InvalidText => json!({"kind": "invalid-text"}),
        Notice::OlderEncoding => json!({"kind": "older-encoding"}),
        Notice::UnevenRows { rows } => json!({"kind": "uneven-rows", "rows": rows}),
        Notice::Formulas { cells } => json!({"kind": "formulas", "rows": cells}),
        Notice::HiddenSheets(names) => json!({"kind": "hidden-sheets", "lines": names}),
        Notice::LinesAbove(lines) => json!({"kind": "lines-above", "lines": lines}),
    }
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Object => "object",
        Kind::Array => "list",
        Kind::String => "text",
        Kind::Number => "number",
        Kind::Bool => "boolean",
        Kind::Null => "null",
        Kind::Element => "element",
        Kind::Attribute => "attribute",
        Kind::Text => "content",
    }
}

pub fn node(node: &Node) -> Value {
    json!({
        "id": node.at.id,
        "line": node.at.line,
        "step": node.step,
        "name": node.name,
        "kind": kind_name(node.kind),
        "preview": node.preview,
        "shortened": node.shortened,
        "children": node.children,
        "attributes": node.attributes,
        "hint": null,
    })
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// A node with the first short value inside it, which tells the items of a
/// list apart without opening them.
pub fn node_with_hint(document: &Document, of: &Node) -> Value {
    let mut value = node(of);
    if of.preview.is_none()
        && matches!(of.kind, Kind::Object | Kind::Element)
        && let Ok(page) = document.children(of.at, 0, 4, HINT_TIME)
    {
        let short = |n: &&Node| {
            n.name.is_some() && !n.shortened && n.preview.as_ref().is_some_and(|p| p.len() <= 120)
        };
        // An identifier is a poor description if there is anything better.
        let telling = |n: &&Node| short(n) && !n.preview.as_deref().is_some_and(is_uuid);
        let mut items = page.items.iter();
        let found = items.clone().find(telling).or_else(|| items.find(short));
        if let Some(found) = found {
            value["hint"] = json!({"name": found.name, "text": found.preview});
        }
    }
    value
}

pub fn at(id: u64, line: u64) -> NodeRef {
    NodeRef { id, line }
}
