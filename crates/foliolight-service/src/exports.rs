// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Saving a table or the numbers of a chart as CSV or XLSX. Where to save
//! always comes from the save dialog, never from the window.

use crate::comment_calls::Sharing;
use crate::failure::{Answer, Failure};
use crate::libraries::LOOSE;
use crate::session::{FIRST_WAIT, Session};
use crate::tables::unknown;
use crate::viewing::{RowsAsked, find_dataset, find_section, find_view, select, waiting};
use crate::{Service, plain_path, read};
use foliolight_core::config::{write_through, write_whole};
use foliolight_core::dataset::{Cell, FieldType, Table};
use foliolight_core::dates::from_day_number;
use foliolight_core::export::{Kind, Value as Out, Written, csv, file_name, xlsx};
use foliolight_core::view::{Body, Dataset, Formatter, NOT_STATED, Section, Shape, View, shown};
use serde::Deserialize;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Most a chart can hold. The window sends those numbers itself.
const MAX_CHART_ROWS: usize = 10_000;
const MAX_CHART_COLUMNS: usize = 300;
/// Longest text taken from the window, in characters.
const MAX_WORDS: usize = 2000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asked {
    view: String,
    /// What is exported, for the file name and the sheet.
    name: String,
    format: String,
    #[serde(default)]
    raw: bool,
    #[serde(default)]
    all_fields: bool,
    /// Also write a text file that says where a CSV came from.
    #[serde(default)]
    about: bool,
    /// Whether a file with the same name may be replaced. Without this, the
    /// dialog that chose the name has asked.
    replace: Option<bool>,
    /// Filters and order in words, as the window shows them.
    #[serde(default)]
    filters: Vec<String>,
    /// The filters a person added, for the file name.
    #[serde(default)]
    short: String,
    #[serde(default)]
    order: String,
    /// The table section and its question, or the numbers of a chart.
    section: Option<String>,
    question: Option<RowsAsked>,
    chart: Option<Chart>,
}

#[derive(Deserialize)]
struct Chart {
    headings: Vec<String>,
    rows: Vec<Vec<Value>>,
}

#[derive(Deserialize)]
struct OfJob {
    job: u64,
}

struct Column {
    field: String,
    label: String,
    shape: Shape,
    number: bool,
}

enum Content {
    Table {
        table: Arc<Table>,
        rows: Arc<Vec<u32>>,
        columns: Vec<Column>,
        raw: bool,
    },
    Chart(Vec<Vec<Out>>),
}

/// Everything needed to write one file, except where.
pub struct Plan {
    session: Arc<Session>,
    kind: Kind,
    name: String,
    headings: Vec<String>,
    content: Content,
    about_file: bool,
    replace: Option<bool>,
    about: Vec<(String, String)>,
}

/// A file about to be written, waiting for the user to agree to its folder.
pub struct Pending {
    id: u64,
    work: Work,
    path: PathBuf,
}

/// What is written.
pub enum Work {
    Table(Box<Plan>),
    Comments(Box<Sharing>),
}

#[derive(Default)]
pub struct Job {
    path: PathBuf,
    total: usize,
    written: AtomicUsize,
    /// Folders with comments that could not be read.
    unread: AtomicUsize,
    stop: AtomicBool,
    done: Mutex<Option<Answer<Written>>>,
    ready: Condvar,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Text from the window or a file, on one line and not without end.
fn one_line(text: &str) -> String {
    let plain = text.chars().map(|c| if c.is_control() { ' ' } else { c });
    plain.take(MAX_WORDS).collect()
}

fn utc(millis: i64) -> String {
    let (year, month, day) = from_day_number(millis.div_euclid(86_400_000));
    let minutes = millis.rem_euclid(86_400_000) / 60_000;
    let (hour, minute) = (minutes / 60, minutes % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn columns(view: &View, dataset: &Dataset, section: &Section, all: bool) -> Answer<Vec<Column>> {
    let Body::Table(body) = &section.body else {
        return Err(Failure::with("bad-request", "not a table"));
    };
    let kind = |id: &str| {
        let found = dataset.definition.fields.iter().find(|f| f.id == id);
        found.map(|f| f.kind)
    };
    let usual = |id: &str| {
        let format = match kind(id) {
            Some(FieldType::Boolean) => Formatter::Boolean,
            Some(FieldType::Date) => Formatter::Date,
            _ => Formatter::Text,
        };
        Shape {
            format,
            ..Shape::default()
        }
    };
    let number = |id: &str| matches!(kind(id), Some(FieldType::Number | FieldType::Count));
    let mut out: Vec<Column> = body
        .columns
        .iter()
        .map(|c| Column {
            field: c.field.clone(),
            label: c.label.clone(),
            shape: c.shape.clone(),
            number: number(&c.field),
        })
        .collect();
    let mut add = |id: &str, at_start: bool| {
        if out.iter().any(|c| c.field == id) {
            return;
        }
        // Another table of the view may have words for the values.
        let sections = view.sections();
        let known = sections.iter().find_map(|s| match &s.body {
            Body::Table(t) if s.dataset.as_deref() == Some(&dataset.id) => {
                t.columns.iter().find(|c| c.field == id)
            }
            _ => None,
        });
        let column = Column {
            field: id.to_owned(),
            label: dataset.label(id).to_owned(),
            shape: known.map_or_else(|| usual(id), |c| c.shape.clone()),
            number: number(id),
        };
        out.insert(if at_start { 0 } else { out.len() }, column);
    };
    // Groups are headings on screen, and a column in a file.
    if let Some(group) = &body.group_by {
        add(group, true);
    }
    if all {
        for field in &dataset.definition.fields {
            add(&field.id, false);
        }
        for derived in &dataset.definition.derived {
            add(&derived.id, false);
        }
    }
    Ok(out)
}

fn out(cell: &Cell, column: &Column, raw: bool) -> Out {
    match cell {
        Cell::Missing if raw => Out::Empty,
        Cell::Missing => Out::Text(NOT_STATED.into()),
        Cell::Unreadable(text) => Out::Text(text.clone()),
        _ => {
            let text = cell.text();
            let words = if raw {
                text.to_owned()
            } else {
                shown(text, &column.shape)
            };
            if column.number && words == text {
                Out::Number(words)
            } else {
                Out::Text(words)
            }
        }
    }
}

fn chart(given: Chart) -> Answer<(Vec<String>, Vec<Vec<Out>>)> {
    let wide = given.headings.len();
    let fits = given.rows.len() <= MAX_CHART_ROWS
        && (1..=MAX_CHART_COLUMNS).contains(&wide)
        && given.rows.iter().all(|r| r.len() == wide);
    if !fits {
        return Err(Failure::with("bad-request", "not a chart"));
    }
    let value = |value: Value| match value {
        Value::Null => Ok(Out::Empty),
        Value::Number(n) => Ok(Out::Number(n.to_string())),
        Value::String(text) => Ok(Out::Text(text.chars().take(MAX_WORDS).collect())),
        _ => Err(Failure::with("bad-request", "not a chart value")),
    };
    let rows = given.rows.into_iter();
    let rows = rows.map(|row| row.into_iter().map(value).collect());
    let headings = given.headings.iter().map(|h| one_line(h)).collect();
    Ok((headings, rows.collect::<Answer<_>>()?))
}

impl Plan {
    fn total(&self) -> usize {
        match &self.content {
            Content::Table { rows, .. } => rows.len(),
            Content::Chart(rows) => rows.len(),
        }
    }

    fn row(&self, at: usize) -> io::Result<Option<Vec<Out>>> {
        match &self.content {
            Content::Chart(rows) => Ok(rows.get(at).cloned()),
            Content::Table {
                table,
                rows,
                columns,
                raw,
            } => {
                let Some(row) = rows.get(at) else {
                    return Ok(None);
                };
                let each = columns.iter().map(|column| {
                    let cell = table.cell(*row as usize, &column.field);
                    let cell = cell.map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
                    Ok(out(cell, column, *raw))
                });
                each.collect::<io::Result<_>>().map(Some)
            }
        }
    }

    /// Where the rows came from, for the last sheet or the text file.
    fn about(&self, written: &Written, sha256: Option<&str>) -> Vec<(String, String)> {
        let hash = sha256.unwrap_or("Could not be calculated");
        let mut lines = self.about.clone();
        let mut add = |name: &str, text: String| lines.push((name.into(), text));
        add("SHA-256 of the source file", hash.into());
        add("Rows", written.rows.to_string());
        if written.shortened > 0 {
            let n = written.shortened;
            add(
                "Shortened",
                format!("{n} values were too long for a cell and end in [truncated]"),
            );
        }
        add("Exported", utc(crate::tables::now()));
        add("Foliolight version", env!("CARGO_PKG_VERSION").into());
        add(
            "Note",
            "Exported by Foliolight for review convenience. This is not an official record. \
             The source file is authoritative."
                .into(),
        );
        lines
    }

    fn write(&self, job: &Job) -> io::Result<Written> {
        let stopped = || job.stop.load(Relaxed);
        let cancelled = || io::Error::from(io::ErrorKind::Interrupted);
        let sha256 = self.session.final_sha256(&stopped);
        if stopped() {
            return Err(cancelled());
        }
        let mut at = 0;
        let mut next = || {
            if stopped() {
                return Err(cancelled());
            }
            let row = self.row(at)?;
            at += 1;
            job.written.store(at.min(job.total), Relaxed);
            Ok(row)
        };
        if self.kind == Kind::Xlsx {
            let about = |written: &Written| self.about(written, sha256.as_deref());
            return write_through(&job.path, |file| {
                xlsx(file, &self.name, &self.headings, &mut next, &about)
            });
        }
        // The data file takes its name only once its description is saved, so
        // a failure leaves neither behind.
        write_through(&job.path, |file| {
            let written = csv(file, &self.headings, &mut next)?;
            if self.about_file {
                let lines = self.about(&written, sha256.as_deref());
                write_through(&about_path(&job.path), |file| {
                    write!(file, "{ABOUT_HEAD}\r\n\r\n")?;
                    for (name, text) in lines {
                        write!(file, "{name}: {text}\r\n")?;
                    }
                    Ok(())
                })?;
            }
            Ok(written)
        })
    }
}

impl Work {
    fn ending(&self) -> &'static str {
        match self {
            Self::Table(plan) => plan.kind.extension(),
            Self::Comments(sharing) => sharing.ending(),
        }
    }

    fn total(&self) -> usize {
        match self {
            Self::Table(plan) => plan.total(),
            // Known once they are collected.
            Self::Comments(_) => 0,
        }
    }

    fn write(&self, job: &Job) -> Answer<Written> {
        match self {
            Self::Table(plan) => plan.write(job).map_err(|e| failed(&e)),
            Self::Comments(sharing) => {
                let (bytes, rows, unread) = sharing.collect(&|| job.stop.load(Relaxed))?;
                write_whole(&job.path, &bytes).map_err(|e| failed(&e))?;
                job.unread.store(unread, Relaxed);
                Ok(Written { rows, shortened: 0 })
            }
        }
    }
}

fn failed(error: &io::Error) -> Failure {
    match error.kind() {
        io::ErrorKind::Interrupted => Failure::new("cancelled"),
        io::ErrorKind::PermissionDenied => Failure::new("export-denied"),
        io::ErrorKind::StorageFull => Failure::new("export-full"),
        kind => Failure::with("export-failed", kind.to_string()),
    }
}

/// How every description file begins.
const ABOUT_HEAD: &str = "\u{feff}About this export";

/// Whether a file is a description written by an earlier export.
fn is_description(path: &Path) -> bool {
    let mut start = [0; ABOUT_HEAD.len()];
    let plain = path.symlink_metadata().is_ok_and(|m| m.is_file());
    plain
        && File::open(path)
            .and_then(|mut f| f.read_exact(&mut start))
            .is_ok()
        && start == ABOUT_HEAD.as_bytes()
}

/// `findings.csv` is described by `findings.about.txt`.
fn about_path(path: &Path) -> PathBuf {
    path.with_extension("about.txt")
}

impl Service {
    pub(crate) fn export_call(&self, command: &str, args: Value) -> Answer<Value> {
        match command {
            "export" => {
                let session = self.session(&args)?;
                self.export(session, read(args)?)
            }
            // The user agreed to save inside a library.
            "exportAnyway" => {
                let id = read::<OfJob>(args)?.job;
                let pending = self.state().pending.take();
                let pending = pending.filter(|p| p.id == id);
                let pending = pending.ok_or_else(|| Failure::new("closed"))?;
                self.start_export(pending)
            }
            "exportStatus" => self.export_status(&*self.job(args)?),
            "exportCancel" => {
                self.job(args)?.stop.store(true, Relaxed);
                Ok(Value::Null)
            }
            "exportReveal" => {
                self.host.reveal(&self.job(args)?.path)?;
                Ok(Value::Null)
            }
            _ => Err(Failure::with("unknown-command", command)),
        }
    }

    fn job(&self, args: Value) -> Answer<Arc<Job>> {
        let id = read::<OfJob>(args)?.job;
        let job = self.state().exports.get(&id).cloned();
        job.ok_or_else(|| Failure::new("closed"))
    }

    fn export(&self, session: Arc<Session>, asked: Asked) -> Answer<Value> {
        let settings = self.state().settings.config.export.clone();
        if !settings.enabled {
            return Err(Failure::new("export-off"));
        }
        let kind = match asked.format.as_str() {
            "csv" => Kind::Csv,
            "xlsx" => Kind::Xlsx,
            other => return Err(Failure::with("bad-request", other)),
        };
        let shelf = self.shelf_for(&session, &asked.view);
        let view = find_view(&shelf, &asked.view)?;
        let is_chart = asked.chart.is_some();
        let (headings, content) = match (asked.chart, asked.section, asked.question) {
            (Some(given), None, None) => {
                let (headings, rows) = chart(given)?;
                (headings, Content::Chart(rows))
            }
            (None, Some(section), Some(question)) => {
                let section = find_section(view, &section)?;
                let dataset = find_dataset(view, &question.dataset)?;
                if section.dataset.as_deref() != Some(&dataset.id) || question.view != view.id {
                    return Err(Failure::with("bad-request", "not of this table"));
                }
                let columns = columns(view, dataset, section, asked.all_fields)?;
                let table = match self.table(&session, view, dataset)? {
                    Ok(table) => table,
                    Err(read) => return Ok(waiting(read)),
                };
                for column in &columns {
                    table.has_values(&column.field).map_err(unknown)?;
                }
                let rows = Arc::new(select(&table, dataset, &question)?);
                let headings = columns.iter().map(|c| c.label.clone()).collect();
                let raw = asked.raw;
                let content = Content::Table {
                    table,
                    rows,
                    columns,
                    raw,
                };
                (headings, content)
            }
            _ => return Err(Failure::with("bad-request", "a table or a chart")),
        };

        let place = self.place(&session.library)?;
        let (system, inside) = place.split(&session.relative);
        let folder = inside.rsplit_once('/').map_or("", |p| p.0);
        let folders: Vec<&str> = folder.split('/').filter(|n| !n.is_empty()).collect();
        let loose = session.library.starts_with(LOOSE);
        let document_type = place.rules.document_type(&folders).filter(|_| !loose);
        let source = session.relative.rsplit('/').next().unwrap_or_default();
        let filters: Vec<String> = asked.filters.iter().map(|f| one_line(f)).collect();
        let stated = |text: &str| {
            if text.is_empty() {
                "None".to_owned()
            } else {
                one_line(text)
            }
        };
        let mut about = vec![
            ("Source file".to_owned(), one_line(source)),
            (
                "Source path".into(),
                one_line(&session.location.shown().to_string_lossy()),
            ),
        ];
        if !loose {
            about.push(("System".into(), stated(&system)));
            let label = document_type.map_or("Not known", |t| place.rules.type_label(t));
            about.push(("Document type".into(), stated(label)));
        }
        about.push((
            "View".into(),
            format!("{} {} ({})", view.name, view.version, view.id),
        ));
        about.push(("Exported part".into(), one_line(&asked.name)));
        about.push(("Filters".into(), stated(&filters.join("; "))));
        if !is_chart {
            about.push(("Order".into(), stated(&asked.order)));
            let values = if asked.raw {
                "As in the file"
            } else {
                "As shown"
            };
            about.push(("Values".into(), values.into()));
        }

        let source = source.strip_suffix(".gz").unwrap_or(source);
        let stem = source.rsplit_once('.').map_or(source, |(stem, _)| stem);
        let name = if is_chart {
            format!("{} (chart data)", asked.name)
        } else {
            asked.name.clone()
        };
        let filter: String = asked.short.chars().take(40).collect();
        let suggested = file_name(
            &[stem, document_type.unwrap_or(""), &name, &filter],
            kind.extension(),
        );

        let Some(chosen) = self.ask_where(&suggested) else {
            return Ok(json!({"cancelled": true}));
        };
        let plan = Plan {
            session,
            kind,
            name: one_line(&asked.name),
            headings,
            content,
            about_file: asked.about && kind == Kind::Csv,
            replace: asked.replace,
            about,
        };
        self.save_as(&chosen, Work::Table(Box::new(plan)))
    }

    pub(crate) fn ask_where(&self, suggested: &str) -> Option<PathBuf> {
        let (last, start) = {
            let state = self.state();
            let start = state.settings.config.export.start_folder.clone();
            (state.export_folder.clone(), start)
        };
        let last = last.filter(|f| start == "last-used" && f.is_dir());
        let start = last.or_else(|| self.host.downloads());
        self.host.choose_save(suggested, start.as_deref())
    }

    /// Start writing, or ask first when the place is inside a library.
    pub(crate) fn save_as(&self, chosen: &Path, work: Work) -> Answer<Value> {
        let (path, inside_library) = self.check_target(chosen, &work)?;
        let id = self.next.fetch_add(1, Relaxed);
        let pending = Pending { id, work, path };
        if inside_library {
            let path = plain_path(pending.path.clone());
            self.state().pending = Some(pending);
            return Ok(json!({"ask": "inside-library", "job": id, "path": path}));
        }
        self.start_export(pending)
    }

    /// The full path to write, and whether it is inside a library. Package
    /// files are never replaced.
    fn check_target(&self, chosen: &Path, work: &Work) -> Answer<(PathBuf, bool)> {
        let bad = || Failure::new("export-place");
        let mut name: OsString = chosen.file_name().ok_or_else(bad)?.to_owned();
        let ending = work.ending();
        let has_ending = chosen
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ending));
        if !has_ending {
            name.push(format!(".{ending}"));
        }
        let folder = chosen.parent().ok_or_else(bad)?.canonicalize()?;
        let path = folder.join(name);
        let exists = path.symlink_metadata().is_ok();
        let (roots, open) = {
            let state = self.state();
            let libraries = &state.settings.config.libraries;
            let roots: Vec<PathBuf> = libraries.iter().map(|l| l.path.clone()).collect();
            let open: Vec<PathBuf> = state
                .sessions
                .values()
                .map(|s| s.location.file.clone())
                .collect();
            (roots, open)
        };
        // Not while holding the lock: a network share may be slow.
        let inside = roots
            .iter()
            .filter_map(|r| r.canonicalize().ok())
            .any(|r| folder.starts_with(r));
        let about = about_path(&path);
        let replace = match work {
            Work::Table(plan) => plan.replace,
            Work::Comments(_) => None,
        };
        let with_about = matches!(work, Work::Table(plan) if plan.about_file);
        let targets = [Some(&path), with_about.then_some(&about)];
        for target in targets.into_iter().flatten() {
            let real = target.canonicalize().ok();
            let is_open = |p: &PathBuf| p.canonicalize().ok() == real;
            if real.is_some() && open.iter().any(is_open) {
                return Err(Failure::new("export-source"));
            }
            // The dialog asked about replacing the name it was given only.
            // The description that went with that file may go with it.
            let asked = !inside && replace.unwrap_or(has_ending && exists);
            let agreed = asked && (target == &path || is_description(target));
            if target.symlink_metadata().is_ok() && !agreed {
                let name = target.file_name().unwrap_or_default().to_string_lossy();
                return Err(Failure::with("export-exists", name));
            }
            if target.is_dir() {
                return Err(bad());
            }
        }
        Ok((path, inside))
    }

    fn start_export(&self, pending: Pending) -> Answer<Value> {
        let Pending { id, work, path } = pending;
        let job = Arc::new(Job {
            path,
            total: work.total(),
            ..Job::default()
        });
        {
            let mut state = self.state();
            state.export_folder = job.path.parent().map(Path::to_path_buf);
            state.exports.retain(|_, j| lock(&j.done).is_none());
            state.exports.insert(id, Arc::clone(&job));
        }
        let worker = Arc::clone(&job);
        std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let result = work.write(&worker);
                *lock(&worker.done) = Some(result);
                worker.ready.notify_all();
            })?;
        Ok(json!({ "job": id }))
    }

    fn export_status(&self, job: &Job) -> Answer<Value> {
        let done = lock(&job.done);
        let waited = job
            .ready
            .wait_timeout_while(done, FIRST_WAIT, |d| d.is_none());
        let (done, _) = waited.unwrap_or_else(PoisonError::into_inner);
        match done.as_ref() {
            None => Ok(json!({
                "done": false, "rows": job.written.load(Relaxed), "total": job.total,
            })),
            Some(Err(failure)) => Err(failure.clone()),
            Some(Ok(written)) => Ok(json!({
                "done": true,
                "rows": written.rows,
                "total": job.total,
                "shortened": written.shortened,
                "unread": job.unread.load(Relaxed),
                "path": plain_path(job.path.clone()),
            })),
        }
    }
}
