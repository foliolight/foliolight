// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Links to an item in another file of the same system. The other file is
//! found through the library's rules, never from text in a document, and it
//! is read only after someone selects a link.

use crate::comment_calls::key_paths;
use crate::failure::{Answer, Failure};
use crate::libraries::{LOOSE, Place, binding, pin_key};
use crate::session::Session;
use crate::viewing::suit;
use crate::{Service, lookup, read};
use foliolight_core::comments::{Anchor, Finder, Kind, pointer};
use foliolight_core::document::Document;
use foliolight_core::library::{self, Entry, EntryKind};
use foliolight_core::parsers::node::Flow;
use foliolight_core::versions::{Candidate, date_of, order};
use foliolight_core::view::IdKind;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Folders looked through in one system.
const MAX_FOLDERS: usize = 2000;
/// Files whose date is read from inside them.
const MAX_DATES: usize = 200;
const MAX_ID: usize = 1000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    document_type: String,
    #[serde(default)]
    same_period: bool,
    /// The view that says which field names a record. Files shown with it go
    /// before others.
    #[serde(default)]
    view: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    id_kind: String,
    /// The view that says which field names a record.
    #[serde(default)]
    view: Option<String>,
}

/// Every document of one type in a system. Only names are read. Links that
/// lead out of the system's folder are left out, though they stay in the
/// library.
fn documents(
    place: &Place,
    system: &str,
    wanted: &str,
    stop: &dyn Fn() -> bool,
) -> Answer<Vec<Entry>> {
    let root = place.resolve(system)?.canonicalize()?;
    let is_inside = |entry: &Entry| {
        !place.rules.follow_links
            || place
                .root
                .join(&entry.path)
                .canonicalize()
                .is_ok_and(|real| real.starts_with(&root))
    };
    let mut found = Vec::new();
    let mut waiting = vec![system.to_owned()];
    let mut looked = 0;
    while let Some(folder) = waiting.pop() {
        looked += 1;
        if stop() {
            return Err(Failure::new("cancelled"));
        }
        if looked > MAX_FOLDERS {
            break;
        }
        let list = library::list(&place.root, &folder, &place.rules, &mut || Flow::Continue);
        for entry in list.into_iter().flat_map(|l| l.entries) {
            let own = entry.document_type.as_deref();
            match entry.kind {
                EntryKind::Folder if is_inside(&entry) => waiting.push(entry.path),
                EntryKind::Document
                    if own.is_some_and(|t| t.eq_ignore_ascii_case(wanted)) && is_inside(&entry) =>
                {
                    found.push(entry);
                }
                _ => {}
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// A control ID in the form OSCAL uses, so that `AC-02(4)` is `ac-2.4`.
fn control(text: &str) -> String {
    let text = text
        .trim()
        .to_lowercase()
        .replace('(', ".")
        .replace([')', ' '], "");
    let mut out = String::new();
    let mut last = ' ';
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        let digit_follows = rest.peek().is_some_and(char::is_ascii_digit);
        // Zeros in front say nothing.
        if c == '0' && digit_follows && !last.is_ascii_digit() {
            continue;
        }
        out.push(c);
        last = c;
    }
    out
}

impl Service {
    pub(crate) fn other_call(&self, command: &str, args: Value) -> Answer<Value> {
        let session = self.session(&args)?;
        match command {
            "otherTypes" => {
                let place = self.place(&session.library)?;
                let types = place.rules.document_types().into_iter();
                Ok(types
                    .map(|(id, label)| json!({"id": id, "label": label}))
                    .collect())
            }
            "otherFile" => self.other_file(&session, &read(args)?),
            _ => self.other_item(&session, &read(args)?),
        }
    }

    /// The file of another type that goes with an open one.
    fn other_file(&self, session: &Session, asked: &File) -> Answer<Value> {
        if session.library.starts_with(LOOSE) {
            return Err(Failure::new("other-loose"));
        }
        let place = self.place(&session.library)?;
        let label = place.rules.type_label(&asked.document_type).to_owned();
        let (system, inside) = place.split(&session.relative);
        if inside.is_empty() {
            return Err(Failure::new("other-loose"));
        }
        let (config, pins) = {
            let state = self.state();
            (state.settings.config.clone(), state.pins.clone())
        };
        let limits = config.limits();
        let found = documents(&place, &system, &asked.document_type, &|| {
            session.is_cancelled()
        })?;
        let candidate = |entry: &Entry, with_date: bool| Candidate {
            name: entry.name.clone(),
            modified: entry.modified,
            document_date: (with_date && !entry.cloud_only)
                .then(|| self.dates.of(place.root.join(&entry.path), entry, &limits))
                .flatten(),
        };
        let several = found.len() > 1 || asked.same_period;
        let candidates = found.iter().enumerate();
        let candidates: Vec<_> = candidates
            .map(|(i, e)| candidate(e, several && i < MAX_DATES))
            .collect();
        // The newest of these, by the library's rules.
        let first = |of: &[usize]| {
            let these: Vec<_> = of.iter().map(|i| candidates[*i].clone()).collect();
            let files = order(&these, &place.rules.versioning).files;
            files.first().map(|f| of[f.index])
        };
        let chosen = if asked.same_period {
            let folder = session.on_disk().rsplit_once('/').map_or("", |p| p.0);
            let list = library::list(&place.root, folder, &place.rules, &mut || Flow::Continue)?;
            let own = list.entries.iter().find(|e| e.path == session.on_disk());
            let until = own.and_then(|e| date_of(&candidate(e, true)));
            let dated = candidates.iter().enumerate();
            let dated: Vec<_> = dated
                .filter_map(|(i, c)| Some((date_of(c)?, i)))
                .filter(|(date, _)| until.is_some_and(|until| *date <= until))
                .collect();
            let newest = dated.iter().map(|(date, _)| *date).max();
            let same = dated.iter().filter(|(date, _)| Some(*date) == newest);
            first(&same.map(|(_, i)| *i).collect::<Vec<_>>())
        } else {
            // As the library panel does: each folder and each view has its own
            // current file. The newest of those is meant.
            let mut groups: BTreeMap<(&str, Option<&str>), Vec<usize>> = BTreeMap::new();
            for (i, entry) in found.iter().enumerate() {
                let folder = entry.path.rsplit_once('/').map_or("", |p| p.0);
                let view = binding(&config, &place, &entry.path).map(|b| b.schema.as_str());
                groups.entry((folder, view)).or_default().push(i);
            }
            let wanted = asked.view.as_deref();
            if wanted.is_some() && groups.keys().any(|(_, view)| *view == wanted) {
                groups.retain(|(_, view), _| *view == wanted);
            }
            let is_pinned =
                |i: &usize| pins.contains_key(&pin_key(&session.library, &found[*i].path));
            let current = groups.values().filter_map(|members| {
                let pinned: Vec<_> = members.iter().copied().filter(is_pinned).collect();
                first(if pinned.is_empty() { members } else { &pinned })
            });
            first(&current.collect::<Vec<_>>())
        };
        let Some(chosen) = chosen else {
            let code = if found.is_empty() {
                "other-none"
            } else {
                "other-none-then"
            };
            return Err(Failure::with(code, label));
        };
        Ok(json!({"library": session.library, "path": found[chosen].path}))
    }

    /// Where an identifier leads in an open file, or null.
    fn other_item(&self, session: &Session, asked: &Item) -> Answer<Value> {
        let kind = IdKind::parse(&asked.id_kind)
            .ok_or_else(|| Failure::with("bad-request", &asked.id_kind))?;
        let document = session.document()?;
        let id = asked.id.trim();
        if id.is_empty() || id.len() > MAX_ID {
            return Ok(json!({"address": null}));
        }
        let stop = || session.is_cancelled();
        let address = match kind {
            IdKind::ControlId => {
                let wanted = control(id);
                let same = |text: &str| control(text) == wanted;
                lookup::control(&document, &wanted, &same, &stop)?.map(|w| lookup::address(&w))
            }
            IdKind::Uuid => {
                let same = |text: &str| text.eq_ignore_ascii_case(id);
                lookup::item(&document, id, &["uuid"], &same, &stop)?.map(|w| lookup::address(&w))
            }
            IdKind::Key => self.by_key(session, &document, id, asked.view.as_deref())?,
            IdKind::Pointer => {
                let place = id.strip_prefix('#').unwrap_or(id);
                // Without a step it is the file, not an item in it.
                let way = match place.starts_with('/') {
                    true => document.find_way(place)?,
                    false => Vec::new(),
                };
                (!way.is_empty()).then(|| pointer(&way))
            }
        };
        Ok(json!({"address": address}))
    }

    fn by_key(
        &self,
        session: &Session,
        document: &Document,
        id: &str,
        wanted: Option<&str>,
    ) -> Answer<Option<String>> {
        let shelf = self.shelf();
        let place = self.place(&session.library)?;
        let config = self.state().settings.config.clone();
        let bound = binding(&config, &place, &session.relative);
        let view = if let Some(id) = wanted {
            let found = shelf.get(id);
            found.ok_or_else(|| Failure::with("other-view-missing", id))?
        } else if let Some(view) = bound.and_then(|b| shelf.get(&b.schema)) {
            view
        } else {
            let (_, inside) = place.split(&session.relative);
            let (folders, name) = inside.rsplit_once('/').unwrap_or(("", inside));
            let folders: Vec<_> = folders.split('/').filter(|n| !n.is_empty()).collect();
            let document_type = place.rules.document_type(&folders);
            let (_, views) = suit(&shelf, document, name, document_type)?;
            let view = views.first();
            *view.ok_or_else(|| Failure::new("other-no-view"))?
        };
        let keys = key_paths(&view.view);
        if keys.is_empty() {
            return Err(Failure::new("other-no-view"));
        }
        let stop = || session.is_cancelled();
        let mut finder = Finder::until(document, &stop);
        for (source, key) in keys {
            if stop() {
                return Err(Failure::new("cancelled"));
            }
            let mut anchor = Anchor::file();
            anchor.kind = Kind::SchemaKey;
            anchor.value = id.to_owned();
            anchor.source = source.as_str().to_owned();
            anchor.key = key.as_str().to_owned();
            let found = finder.resolve(&anchor, None)?;
            if !found.way.is_empty() {
                return Ok(Some(pointer(&found.way)));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::control;

    #[test]
    fn control_ids_in_one_form() {
        for (text, wanted) in [
            ("AC-2", "ac-2"),
            ("AC-02(04)", "ac-2.4"),
            ("ac-2 (4)", "ac-2.4"),
            ("ac-20", "ac-20"),
            ("ra-10.0", "ra-10.0"),
        ] {
            assert_eq!(control(text), wanted, "{text}");
        }
    }
}
