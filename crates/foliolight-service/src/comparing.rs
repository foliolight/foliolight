// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! An open file next to another one, usually an older version of it.
//! Comparing runs on its own thread, because both files are read to the end.

use crate::failure::{Answer, Failure};
use crate::session::Session;
use crate::tables::Records;
use crate::viewing::{find_dataset, find_view, waiting, whole_record};
use crate::{Service, read};
use foliolight_core::Limits;
use foliolight_core::compare::{
    Difference, Differences, How, Matched, Outcome, Pair, Record, differences, holds_uuid,
    match_up, prints, rest_differences,
};
use foliolight_core::dataset::{Cell, Table};
use foliolight_core::document::{Document, Format, Shared, from_text};
use foliolight_core::fpath::Path as FPath;
use foliolight_core::parsers::node::{Flow, Kind};
use foliolight_core::tree::Tree;
use foliolight_core::view::{self, Dataset, View};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const FIRST_WAIT: Duration = Duration::from_millis(400);
const MOST_KEPT: usize = 6;
const MAX_ITEMS: usize = 500;
/// What is not in a list of records is compared in memory.
const MOST_IN_MEMORY: u64 = 64 * 1024 * 1024;

#[derive(Deserialize)]
struct Asked {
    /// The session of the other file.
    other: u64,
    #[serde(default)]
    view: Option<String>,
    /// `None` compares what is in no list of records.
    #[serde(default)]
    dataset: Option<String>,
    #[serde(default, rename = "withoutUuids")]
    without_uuids: bool,
    #[serde(default)]
    outcome: Option<String>,
    #[serde(default)]
    search: String,
    #[serde(default)]
    from: usize,
    #[serde(default)]
    count: usize,
}

#[derive(Deserialize)]
struct RecordAsked {
    other: u64,
    view: String,
    dataset: String,
    #[serde(default, rename = "withoutUuids")]
    without_uuids: bool,
    this: Option<usize>,
    #[serde(rename = "otherRow")]
    other_row: Option<usize>,
}

/// What names each record. `None` for all when the records have no names.
struct Side {
    document: Shared,
    records: Arc<Records>,
    source: FPath,
    key: Option<String>,
}

struct Compared {
    matched: Matched,
    this: Vec<Record>,
    other: Vec<Record>,
}

enum Outcomes {
    Records(Compared),
    Rest(Differences),
}

struct Job {
    done: Mutex<Option<Answer<Arc<Outcomes>>>>,
    ready: Condvar,
    read: AtomicU64,
    stop: AtomicBool,
}

#[derive(Default)]
pub struct Comparisons(VecDeque<(String, Arc<Job>)>);

impl Comparisons {
    pub fn stop(&self) {
        self.0
            .iter()
            .for_each(|(_, job)| job.stop.store(true, Relaxed));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Job {
    fn start(work: impl FnOnce(&Job) -> Answer<Outcomes> + Send + 'static) -> Answer<Arc<Self>> {
        let job = Arc::new(Self {
            done: Mutex::default(),
            ready: Condvar::new(),
            read: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        });
        let worker = Arc::clone(&job);
        std::thread::Builder::new()
            .name("compare-files".into())
            .spawn(move || {
                let answer = work(&worker).map(Arc::new);
                *lock(&worker.done) = Some(answer);
                worker.ready.notify_all();
            })?;
        Ok(job)
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }

    fn outcome(&self) -> Answer<Result<Arc<Outcomes>, u64>> {
        let done = lock(&self.done);
        let waited = self
            .ready
            .wait_timeout_while(done, FIRST_WAIT, |d| d.is_none());
        let (done, _) = waited.unwrap_or_else(PoisonError::into_inner);
        match done.as_ref() {
            Some(Ok(found)) => Ok(Ok(Arc::clone(found))),
            Some(Err(failure)) => Err(failure.clone()),
            None => Ok(Err(self.read.load(Relaxed))),
        }
    }

    fn read_side(&self, side: &Side, without_uuids: bool) -> Answer<Vec<Record>> {
        let table = loop {
            if self.is_stopped() {
                return Err(Failure::new("cancelled"));
            }
            if let Ok(table) = side.records.table()? {
                break table;
            }
        };
        let found = prints(&side.document, &side.source, without_uuids, &mut |_| {
            self.read.fetch_add(1, Relaxed);
            if self.is_stopped() {
                Flow::Stop
            } else {
                Flow::Continue
            }
        })?;
        let found = found.ok_or_else(|| Failure::new("cancelled"))?;
        let each = found.into_iter().enumerate().map(|(row, print)| Record {
            key: side.key.as_ref().and_then(|key| name_of(&table, row, key)),
            print,
        });
        Ok(each.collect())
    }
}

fn name_of(table: &Table, row: usize, key: &str) -> Option<String> {
    if row >= table.len() {
        return None;
    }
    match table.cell(row, key).ok()? {
        Cell::Missing => None,
        cell => Some(cell.text().to_owned()).filter(|t| !t.trim().is_empty()),
    }
}

/// The document as one tree. An XML document gets a level above its main
/// element, so that paths start with that element's name.
fn whole(document: &Document) -> Answer<Tree> {
    if document.len() > MOST_IN_MEMORY {
        return Err(Failure::new("too-large-to-compare"));
    }
    let root = document.root()?;
    let tree = document.tree(root.at)?;
    let tree = tree.ok_or_else(|| Failure::new("too-large-to-compare"))?;
    if document.format != Format::Xml {
        return Ok(tree);
    }
    Ok(Tree {
        name: None,
        kind: Kind::Object,
        text: String::new(),
        start: tree.start,
        end: tree.end,
        line: tree.line,
        children: vec![tree],
    })
}

/// JSON and YAML hold the same kind of data. The others do not.
fn family(format: Format) -> Format {
    match format {
        Format::Yaml => Format::Json,
        other => other,
    }
}

/// What is in no list of records. All of a CSV file is in its one list, so
/// only the headings are left.
fn rest_of(
    this: &Document,
    other: &Document,
    sources: &[&FPath],
    without_uuids: bool,
) -> Answer<Differences> {
    let (Some(a), Some(b)) = (this.table(), other.table()) else {
        let (this, other) = (whole(this)?, whole(other)?);
        return Ok(rest_differences(this, other, sources, without_uuids));
    };
    let headings = |columns: &[String]| {
        let text = json!({ "columns": columns }).to_string();
        let document = from_text(&text, Format::Json, &Limits::default())?;
        whole(&document)
    };
    let (a, b) = (headings(&a.columns)?, headings(&b.columns)?);
    Ok(differences(Some(&a), Some(&b), false))
}

fn outcome_word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Different => "different",
        Outcome::OnlyThis => "only-this",
        Outcome::OnlyOther => "only-other",
    }
}

fn difference(found: &Difference) -> Value {
    json!({
        "place": found.place,
        "this": found.this,
        "other": found.other,
        "cut": found.cut,
        "how": match found.how {
            How::Value => "value",
            How::Written => "written",
            How::Order => "order",
        },
    })
}

fn describe(found: &Differences) -> Value {
    json!({
        "differences": found.found.iter().map(difference).collect::<Vec<_>>(),
        "more": found.more,
    })
}

impl Compared {
    fn name(&self, pair: &Pair) -> Option<&str> {
        let this = pair.this.and_then(|i| self.this[i].key.as_deref());
        this.or_else(|| pair.other.and_then(|i| self.other[i].key.as_deref()))
    }

    fn page(&self, asked: &Asked) -> Value {
        let count = |outcome| {
            let same = self.matched.pairs.iter().filter(|p| p.outcome == outcome);
            same.count()
        };
        let text = asked.search.trim().to_lowercase();
        let wanted: Vec<&Pair> = self
            .matched
            .pairs
            .iter()
            .filter(|p| {
                let wanted = asked.outcome.as_deref();
                wanted.is_none_or(|w| w == outcome_word(p.outcome))
                    && (text.is_empty()
                        || self
                            .name(p)
                            .is_some_and(|n| n.to_lowercase().contains(&text)))
            })
            .collect();
        let page = wanted.iter().skip(asked.from);
        let page = page.take(asked.count.min(MAX_ITEMS)).map(|p| {
            json!({
                "outcome": outcome_word(p.outcome),
                "name": self.name(p),
                "this": p.this,
                "other": p.other,
            })
        });
        json!({
            "same": self.matched.same,
            "different": count(Outcome::Different),
            "onlyThis": count(Outcome::OnlyThis),
            "onlyOther": count(Outcome::OnlyOther),
            "repeated": self.matched.repeated,
            "unnamed": self.matched.unnamed,
            "total": wanted.len(),
            "items": page.collect::<Vec<_>>(),
        })
    }
}

impl Service {
    pub(crate) fn compare_call(&self, command: &str, args: Value) -> Answer<Value> {
        let session = self.session(&args)?;
        match command {
            "compareRecord" => self.compare_record(&session, &read(args)?),
            _ => self.compare(&session, &read(args)?),
        }
    }

    fn other_side(&self, session: &Session, other: u64) -> Answer<Arc<Session>> {
        let other = self.session(&json!({ "session": other }))?;
        let (a, b) = (session.document()?, other.document()?);
        // A workbook is read as JSON, but is not the same kind of file.
        if (family(a.format), a.is_workbook()) != (family(b.format), b.is_workbook()) {
            return Err(Failure::new("other-format"));
        }
        Ok(other)
    }

    /// Both files are read with the view and dataset of this one. The other
    /// file may have no plain table of its own.
    fn side(&self, session: &Session, view: &View, dataset: &Dataset) -> Answer<Side> {
        Ok(Side {
            document: session.document()?,
            records: self.records(session, view, dataset)?,
            source: dataset.definition.source.clone(),
            key: dataset.key.clone(),
        })
    }

    fn compare(&self, session: &Session, asked: &Asked) -> Answer<Value> {
        let other = match self.other_side(session, asked.other) {
            Err(failure) if failure.code == "still-opening" => {
                // The window asks again at once.
                std::thread::sleep(FIRST_WAIT);
                return Ok(waiting(0));
            }
            other => other?,
        };
        let without = asked.without_uuids;
        let question = json!([asked.other, asked.view, asked.dataset, without]).to_string();
        let shelf = asked.view.as_ref().map(|v| self.shelf_for(session, v));
        let view = match (&shelf, &asked.view) {
            (Some(shelf), Some(id)) => Some(find_view(shelf, id)?),
            _ => None,
        };
        let known = {
            let known = lock(&session.comparisons);
            let mut known = known.0.iter();
            known
                .find(|(q, _)| *q == question)
                .map(|(_, j)| Arc::clone(j))
        };
        let job = match known {
            Some(job) => job,
            None => {
                let job = if let (Some(view), Some(dataset)) = (view, &asked.dataset) {
                    let dataset = find_dataset(view, dataset)?;
                    let mut this = self.side(session, view, dataset)?;
                    let mut that = self.side(&other, view, dataset)?;
                    let fields = &dataset.definition.fields;
                    let key = fields.iter().find(|f| Some(&f.id) == dataset.key.as_ref());
                    if without && key.is_some_and(holds_uuid) {
                        this.key = None;
                        that.key = None;
                    }
                    Job::start(move |job| {
                        let this = job.read_side(&this, without)?;
                        let other = job.read_side(&that, without)?;
                        Ok(Outcomes::Records(Compared {
                            matched: match_up(&this, &other),
                            this,
                            other,
                        }))
                    })?
                } else {
                    let documents = [session.document()?, other.document()?];
                    let datasets = view.iter().flat_map(|v| &v.datasets);
                    let sources: Vec<FPath> =
                        datasets.map(|d| d.definition.source.clone()).collect();
                    Job::start(move |_| {
                        let [this, other] = documents;
                        let sources: Vec<&FPath> = sources.iter().collect();
                        let found = rest_of(&this, &other, &sources, without)?;
                        Ok(Outcomes::Rest(found))
                    })?
                };
                let mut known = lock(&session.comparisons);
                known.0.push_back((question, Arc::clone(&job)));
                if known.0.len() > MOST_KEPT
                    && let Some((_, old)) = known.0.pop_front()
                {
                    old.stop.store(true, Relaxed);
                }
                job
            }
        };
        let found = match job.outcome()? {
            Ok(found) => found,
            Err(read) => return Ok(waiting(read)),
        };
        let mut value = match &*found {
            Outcomes::Records(compared) => compared.page(asked),
            Outcomes::Rest(found) => describe(found),
        };
        // Then most of what is listed only says that the view is wrong.
        value["fitsOther"] = json!(match view {
            Some(view) => {
                let document = other.document()?;
                view.fits(&document)?.outcome != view::Outcome::DoesNotFit
            }
            None => true,
        });
        Ok(value)
    }

    fn compare_record(&self, session: &Session, asked: &RecordAsked) -> Answer<Value> {
        let other = self.other_side(session, asked.other)?;
        let shelf = self.shelf_for(session, &asked.view);
        let view = find_view(&shelf, &asked.view)?;
        let dataset = find_dataset(view, &asked.dataset)?;
        let mut address = None;
        let mut read = |session: &Session, row: Option<usize>| -> Answer<Option<Tree>> {
            let Some(row) = row else { return Ok(None) };
            let side = self.side(session, view, dataset)?;
            let Ok(table) = side.records.table()? else {
                return Err(Failure::new("still-opening"));
            };
            if row >= table.len() {
                return Err(Failure::with("bad-request", "no such row"));
            }
            let (tree, at) = whole_record(&side.document, &table, row)?;
            address.get_or_insert(at);
            Ok(Some(tree))
        };
        let this = read(session, asked.this)?;
        let that = read(&other, asked.other_row)?;
        let found = differences(this.as_ref(), that.as_ref(), asked.without_uuids);
        let mut value = describe(&found);
        value["address"] = json!(asked.this.and(address));
        Ok(value)
    }
}
