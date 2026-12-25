// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! What the window can do with comments. Files are written only here, and
//! only for something the user just did.

use crate::comments::{self, Here, Home, Wanted, change, check_writable, home, is_synced, load};
use crate::exports::Work;
use crate::failure::{Answer, Failure};
use crate::libraries::{Dates, LOOSE, Place, binding};
use crate::session::Session;
use crate::tables::now;
use crate::viewing::suit;
use crate::{Service, plain_path, read};
use foliolight_core::comments::{
    Anchor, Comment, Finder, Keyed, Kind, MAX_TEXT, Seen, Severity, State, Status, make, new_id,
    to_csv, to_json, to_markdown,
};
use foliolight_core::config::Config;
use foliolight_core::dataset::Origin;
use foliolight_core::dates::to_iso;
use foliolight_core::export::file_name;
use foliolight_core::fpath::Path as FPath;
use foliolight_core::library::COMMENTS_FILE;
use foliolight_core::view::View;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

const MAX_TAGS: usize = 20;
const MAX_TAG: usize = 50;
/// How long saving waits for the hash of a large file.
const HASH_WAIT: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
struct Words {
    text: String,
    status: Status,
    severity: Option<Severity>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct Add {
    /// The place in the open file, or nothing for the whole document.
    address: Option<String>,
    view: Option<String>,
    #[serde(flatten)]
    words: Words,
}

/// One comment as the window last saw it.
#[derive(Deserialize)]
struct Which {
    id: String,
    updated: String,
}

#[derive(Deserialize)]
struct Edit {
    #[serde(flatten)]
    which: Which,
    #[serde(flatten)]
    words: Words,
}

#[derive(Deserialize)]
struct Move {
    #[serde(flatten)]
    which: Which,
    address: Option<String>,
    view: Option<String>,
}

#[derive(Deserialize)]
struct Share {
    scope: String,
    format: String,
    #[serde(default)]
    status: Vec<Status>,
    #[serde(default)]
    excerpts: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Csv,
    Json,
}

impl Format {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "md" => Some(Self::Markdown),
            "csv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    fn ending(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    pub fn write(
        self,
        all: &[foliolight_core::comments::Shared],
        excerpts: bool,
    ) -> std::io::Result<Vec<u8>> {
        Ok(match self {
            Self::Markdown => to_markdown(all, excerpts).into_bytes(),
            Self::Csv => to_csv(all, excerpts)?,
            Self::Json => serde_json::to_vec_pretty(&to_json(all, excerpts))?,
        })
    }
}

/// Comments to collect and write, with all that is needed to do it later.
pub struct Sharing {
    place: Arc<Place>,
    config: Config,
    pins: BTreeMap<String, String>,
    dates: Arc<Dates>,
    wanted: Wanted,
    status: Vec<Status>,
    excerpts: bool,
    format: Format,
}

impl Sharing {
    pub fn ending(&self) -> &'static str {
        self.format.ending()
    }

    /// The file, how many comments are in it, and how many folders could not
    /// be read.
    pub fn collect(&self, stop: &dyn Fn() -> bool) -> Answer<(Vec<u8>, usize, usize)> {
        let mut found = comments::gather(
            &self.place,
            &self.config,
            &self.pins,
            &self.dates,
            &self.wanted,
            stop,
        )?;
        let wanted = |s: Status| self.status.is_empty() || self.status.contains(&s);
        found.comments.retain(|c| wanted(c.comment.status));
        let bytes = self.format.write(&found.comments, self.excerpts)?;
        Ok((bytes, found.comments.len(), found.unread.len()))
    }
}

/// Text for the file: the same line ends everywhere, and nothing invisible.
fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let keep = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    let text: String = text.chars().filter(keep).collect();
    text.trim().to_owned()
}

impl Words {
    fn cleaned(self) -> Answer<Self> {
        let text = clean(&self.text);
        if text.is_empty() {
            return Err(Failure::new("comment-empty"));
        }
        if text.chars().count() > MAX_TEXT {
            return Err(Failure::new("comment-long"));
        }
        let mut tags: Vec<String> = Vec::new();
        for tag in &self.tags {
            let tag = clean(tag).replace(['\n', '\t'], " ");
            if tag.chars().count() > MAX_TAG {
                return Err(Failure::new("comment-tags"));
            }
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        if tags.len() > MAX_TAGS {
            return Err(Failure::new("comment-tags"));
        }
        Ok(Self { text, tags, ..self })
    }

    fn put(&self, comment: &mut Comment) {
        comment.text.clone_from(&self.text);
        comment.tags.clone_from(&self.tags);
        comment.status = self.status;
        comment.severity = self.severity;
    }
}

/// The comments of one open file.
struct At {
    session: Arc<Session>,
    place: Arc<Place>,
    home: Home,
    folder: PathBuf,
    /// How the comments file names this document.
    name: String,
}

impl At {
    fn here(&self, comments: &[Comment]) -> Answer<Vec<Here>> {
        let document = self.session.document()?;
        let known = self.session.resolutions.lock();
        let mut known = known.unwrap_or_else(PoisonError::into_inner);
        Ok(known.of(&document, comments))
    }

    /// What to remember about this file for a comment that was worked on.
    fn seen(&self, state: Option<State>, at: &str) -> Seen {
        let since = Instant::now();
        let sha256 = self.session.final_sha256(&|| since.elapsed() > HASH_WAIT);
        Seen {
            file: self.name.clone(),
            sha256: sha256.unwrap_or_default(),
            state: state.map_or("unread", State::name).to_owned(),
            at: at.to_owned(),
            more: Map::new(),
        }
    }
}

/// One comment, if it is still as the window saw it.
fn same<'s>(
    store: &'s mut foliolight_core::comments::Store,
    which: &Which,
) -> Answer<&'s mut Comment> {
    let found = store.get_mut(&which.id);
    let found = found.ok_or_else(|| Failure::new("comment-gone"))?;
    if found.updated == which.updated {
        Ok(found)
    } else {
        Err(Failure::new("comment-changed"))
    }
}

/// The records of a view that have a key, and the path of that key in each.
pub(crate) fn key_paths(view: &View) -> Vec<(FPath, FPath)> {
    let keys = view.datasets.iter().filter_map(|dataset| {
        let key = dataset.key.as_ref()?;
        let field = dataset.definition.fields.iter().find(|f| f.id == *key)?;
        let path = match &field.origin {
            Origin::Path(path) => path.clone(),
            Origin::Column(name) => {
                let name = name.replace('\\', "\\\\").replace('"', "\\\"");
                FPath::parse(&format!("\"{name}\"")).ok()?
            }
        };
        Some((dataset.definition.source.clone(), path))
    });
    keys.collect()
}

impl Service {
    pub(crate) fn comment_call(&self, command: &str, args: Value) -> Answer<Value> {
        let session = self.session(&args)?;
        if session.location.inside.is_some() {
            // Comments are kept beside a file, and nothing is written in archives.
            return Err(Failure::new("comments-archive"));
        }
        if command == "commentExport" {
            return self.share(&session, &read(args)?);
        }
        let place = self.place(&session.library)?;
        let home = home(&place, &session.relative);
        let at = At {
            folder: home.path(&place)?,
            name: home.name_of(&session.relative).to_owned(),
            session,
            place,
            home,
        };
        if command == "comments" {
            return self.comments(&at);
        }
        if command == "commentStart" {
            // A file that cannot be read must not be replaced either.
            load(&at.folder)?;
            check_writable(&at.folder)?;
            return Ok(Value::Null);
        }
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            "commentAdd" => self.add(&at, read(args)?),
            "commentEdit" => {
                let asked: Edit = read(args)?;
                let words = asked.words.cleaned()?;
                Self::rework(&at, &asked.which, |comment, _| {
                    words.put(comment);
                    Ok(())
                })
            }
            "commentConfirm" => self.confirm(&at, &read(args)?),
            "commentMove" => self.move_to(&at, &read(args)?),
            "commentDelete" => {
                let asked: Which = read(args)?;
                change(&at.folder, &at.home, |store| {
                    same(store, &asked)?;
                    store.comments.retain(|c| c.id != asked.id);
                    Ok(Value::Null)
                })
            }
            _ => Err(Failure::with("unknown-command", command)),
        }
    }

    fn comments(&self, at: &At) -> Answer<Value> {
        let settings = self.state().settings.config.comments.clone();
        let (store, problem) = match load(&at.folder) {
            Ok(store) => (store, None),
            Err(failure) => (None, Some(failure)),
        };
        let exists = store.is_some() || problem.is_some();
        let all = store.unwrap_or_default().comments;
        let mut others = 0;
        let mut shown = Vec::new();
        for (comment, here) in all.iter().zip(at.here(&all)?) {
            if !at.home.applies(comment, &at.name, here.state) {
                others += 1;
                continue;
            }
            shown.push(json!({
                "id": comment.id,
                "title": comment.anchor.title(),
                "wholeFile": comment.anchor.kind == Kind::File,
                "state": here.state.map_or("unread", State::name),
                "address": here.address,
                "line": here.line,
                "now": here.now,
                "excerpt": comment.excerpt,
                "text": comment.text,
                "author": comment.author,
                "created": comment.created,
                "updated": comment.updated,
                "status": comment.status,
                "severity": comment.severity,
                "tags": comment.tags,
                "seenIn": comment.seen_in,
            }));
        }
        let folder = plain_path(at.folder.clone());
        Ok(json!({
            "comments": shown,
            "others": others,
            "problem": problem,
            "exists": exists,
            "file": COMMENTS_FILE,
            "folder": folder.file_name().map(|n| n.to_string_lossy()),
            "mixed": at.home.mixed,
            "synced": is_synced(&folder),
            "author": settings.author,
            "noticed": settings.noticed.contains(&notice_for(&at.session)),
            "notice": notice_for(&at.session),
        }))
    }

    /// The best way to say what a place is, with the views made for this file.
    fn anchor(
        &self,
        at: &At,
        address: Option<&str>,
        view: Option<&str>,
    ) -> Answer<(Anchor, Option<String>, Option<String>)> {
        let Some(address) = address.filter(|a| !a.is_empty()) else {
            return Ok((Anchor::file(), None, None));
        };
        let document = at.session.document()?;
        let shelf = match view {
            Some(view) => self.shelf_for(&at.session, view),
            None => self.shelf(),
        };
        let config = self.state().settings.config.clone();
        let bound = binding(&config, &at.place, &at.session.relative).map(|b| b.schema.as_str());
        let mut views: Vec<_> = [view, bound]
            .into_iter()
            .flatten()
            .filter_map(|id| shelf.get(id))
            .collect();
        if views.is_empty() {
            let name = at.name.rsplit('/').next().unwrap_or(&at.name);
            let (_, matching) = suit(&shelf, &document, name, at.home.document_type.as_deref())?;
            views = matching;
        }
        let keys: Vec<_> = views.iter().flat_map(|v| key_paths(&v.view)).collect();
        let keyed: Vec<_> = keys
            .iter()
            .map(|(source, key)| Keyed { source, key })
            .collect();
        let oscal = foliolight_core::oscal::identify(&document).ok().flatten();
        let made = make(
            &mut Finder::new(&document),
            oscal.is_some(),
            &keyed,
            address,
        )?;
        let made = made.ok_or_else(|| Failure::new("comment-place"))?;
        let (mut anchor, mut excerpt) = (made.anchor, made.excerpt);
        if !config.comments.store_excerpts {
            anchor.label.clear();
            excerpt = None;
        }
        Ok((anchor, made.fingerprint, excerpt))
    }

    fn add(&self, at: &At, asked: Add) -> Answer<Value> {
        let words = asked.words.cleaned()?;
        let (anchor, fingerprint, excerpt) =
            self.anchor(at, asked.address.as_deref(), asked.view.as_deref())?;
        let time = to_iso(now());
        let mut comment = Comment {
            id: new_id(),
            anchor,
            fingerprint,
            excerpt,
            seen_in: vec![at.seen(Some(State::Attached), &time)],
            author: self.state().settings.config.comments.author.clone(),
            created: time.clone(),
            updated: time,
            status: words.status,
            severity: None,
            tags: Vec::new(),
            text: String::new(),
            more: Map::new(),
        };
        words.put(&mut comment);
        change(&at.folder, &at.home, |store| {
            store.comments.push(comment.clone());
            Ok(json!({"id": comment.id}))
        })
    }

    /// Change one comment and remember how it does in this file.
    fn rework(
        at: &At,
        which: &Which,
        mut edit: impl FnMut(&mut Comment, &Here) -> Answer<()>,
    ) -> Answer<Value> {
        // Reading the file can take a while, so it is done before.
        let all = load(&at.folder)?.unwrap_or_default().comments;
        let here = at.here(&all)?;
        let here = all.iter().zip(here).find(|(c, _)| c.id == which.id);
        let (_, here) = here.ok_or_else(|| Failure::new("comment-gone"))?;
        let mut time = to_iso(now());
        let seen = at.seen(here.state, &time);
        change(&at.folder, &at.home, |store| {
            let comment = same(store, which)?;
            // Two changes in one second must still differ.
            if comment.updated >= time {
                let last = foliolight_core::dates::parse_iso(&comment.updated);
                time = to_iso(last.unwrap_or_else(now) + 1000);
            }
            comment.saw(seen.clone());
            edit(comment, &here)?;
            comment.updated.clone_from(&time);
            Ok(json!({"id": comment.id}))
        })
    }

    /// The comment still holds for what the place says now.
    fn confirm(&self, at: &At, which: &Which) -> Answer<Value> {
        let mut made = None;
        Self::rework(at, which, |comment, here| {
            if comment.anchor.kind == Kind::File {
                return Ok(());
            }
            if matches!(here.state, None | Some(State::Orphaned)) {
                return Err(Failure::new("comment-place"));
            }
            if made.is_none() {
                made = Some(self.anchor(at, Some(&here.address), None)?);
            }
            let Some((anchor, fingerprint, excerpt)) = made.clone() else {
                return Ok(());
            };
            let by_place = |a: &Anchor| matches!(a.kind, Kind::JsonPointer | Kind::XmlPath);
            // Without the view that knew the key, keep the better anchor.
            if !by_place(&anchor) || by_place(&comment.anchor) {
                let more = std::mem::take(&mut comment.anchor.more);
                comment.anchor = Anchor { more, ..anchor };
            }
            comment.fingerprint = fingerprint;
            comment.excerpt = excerpt;
            attached(comment);
            Ok(())
        })
    }

    /// Attach a comment to another place, or to the document as a whole.
    fn move_to(&self, at: &At, asked: &Move) -> Answer<Value> {
        let (anchor, fingerprint, excerpt) =
            self.anchor(at, asked.address.as_deref(), asked.view.as_deref())?;
        Self::rework(at, &asked.which, |comment, _| {
            comment.anchor = anchor.clone();
            comment.fingerprint.clone_from(&fingerprint);
            // For the whole document, what it was about is still worth knowing.
            if anchor.kind != Kind::File {
                comment.excerpt.clone_from(&excerpt);
            }
            attached(comment);
            Ok(())
        })
    }

    fn share(&self, session: &Session, asked: &Share) -> Answer<Value> {
        let settings = self.state().settings.config.export.clone();
        if !settings.enabled {
            return Err(Failure::new("export-off"));
        }
        let format = Format::parse(&asked.format);
        let format = format.ok_or_else(|| Failure::with("bad-request", &asked.format))?;
        let place = self.place(&session.library)?;
        let home = home(&place, &session.relative);
        let loose = place.id.starts_with(LOOSE);
        let (config, pins) = {
            let state = self.state();
            (state.settings.config.clone(), state.pins.clone())
        };
        let library = config.libraries.iter().find(|l| l.id == place.id);
        let library = library.map_or("", |l| l.name.as_str()).to_owned();
        let mut wanted = Wanted::default();
        let parts = match asked.scope.as_str() {
            "folder" => {
                wanted.folder = Some(home.folder.clone());
                // Not other types that are in folders below this one.
                wanted.only = true;
                vec![home.system.as_str(), home.label.as_str()]
            }
            "system" if !loose && !home.system.is_empty() => {
                wanted.system = Some(home.system.clone());
                vec![home.system.as_str()]
            }
            "library" if !loose => vec![library.as_str()],
            other => return Err(Failure::with("bad-request", other)),
        };
        let parts: Vec<&str> = parts.into_iter().chain(["comments"]).collect();
        let suggested = file_name(&parts, format.ending());
        let Some(chosen) = self.ask_where(&suggested) else {
            return Ok(json!({"cancelled": true}));
        };
        self.save_as(
            &chosen,
            Work::Comments(Box::new(Sharing {
                place,
                config,
                pins,
                dates: Arc::clone(&self.dates),
                wanted,
                status: asked.status.clone(),
                excerpts: asked.excerpts,
                format,
            })),
        )
    }
}

/// It was just attached to what this file says.
fn attached(comment: &mut Comment) {
    if let Some(last) = comment.seen_in.last_mut() {
        State::Attached.name().clone_into(&mut last.state);
    }
}

/// Files opened on their own share one notice.
fn notice_for(session: &Session) -> String {
    if session.library.starts_with(LOOSE) {
        LOOSE.to_owned()
    } else {
        session.library.clone()
    }
}
