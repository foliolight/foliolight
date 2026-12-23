// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Links to an item in another file of the same system. The other file is
//! found through the library's rules, never from text in a document, and it
//! is read only after someone selects a link.

use crate::comment_calls::key_paths;
use crate::failure::{Answer, Failure};
use crate::libraries::{LOOSE, Place, pin_key};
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

/// Every document of one type in a system. Only names are read.
fn documents(place: &Place, system: &str, wanted: &str) -> Vec<Entry> {
    let mut found = Vec::new();
    let mut waiting = vec![system.to_owned()];
    let mut looked = 0;
    while let Some(folder) = waiting.pop() {
        looked += 1;
        if looked > MAX_FOLDERS {
            break;
        }
        let list = library::list(&place.root, &folder, &place.rules, &mut || Flow::Continue);
        for entry in list.into_iter().flat_map(|l| l.entries) {
            let own = entry.document_type.as_deref();
            match entry.kind {
                EntryKind::Folder => waiting.push(entry.path),
                EntryKind::Document if own.is_some_and(|t| t.eq_ignore_ascii_case(wanted)) => {
                    found.push(entry);
                }
                _ => {}
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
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
        let found = documents(&place, &system, &asked.document_type);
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
        let chosen = if asked.same_period {
            let folder = session.on_disk().rsplit_once('/').map_or("", |p| p.0);
            let list = library::list(&place.root, folder, &place.rules, &mut || Flow::Continue)?;
            let own = list.entries.iter().find(|e| e.path == session.on_disk());
            let until = own.and_then(|e| date_of(&candidate(e, true)));
            let dated = candidates.iter().enumerate();
            dated
                .filter_map(|(i, c)| Some((date_of(c)?, i)))
                .filter(|(date, _)| until.is_some_and(|until| *date <= until))
                .max()
                .map(|(_, i)| i)
        } else {
            let files = order(&candidates, &place.rules.versioning).files;
            let is_pinned =
                |i: usize| pins.contains_key(&pin_key(&session.library, &found[i].path));
            let pinned = files.iter().find(|f| is_pinned(f.index));
            pinned.or(files.first()).map(|f| f.index)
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
        let address = match kind {
            IdKind::ControlId => {
                let wanted = control(id);
                let same = |text: &str| control(text) == wanted;
                let mut way = None;
                for text in [wanted.as_str(), id] {
                    if way.is_none() {
                        way = lookup::item(&document, text, &["control-id", "id"], &same)?;
                    }
                }
                way.map(|w| lookup::address(&w))
            }
            IdKind::Uuid => {
                let same = |text: &str| text.eq_ignore_ascii_case(id);
                lookup::item(&document, id, &["uuid"], &same)?.map(|w| lookup::address(&w))
            }
            IdKind::Key => self.by_key(session, &document, id, asked.view.as_deref())?,
            IdKind::Pointer => {
                let way = document.find_way(id.trim_start_matches('#'))?;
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
        let view = match wanted.and_then(|s| shelf.get(s)) {
            Some(view) => view,
            None => {
                let name = session.relative.rsplit('/').next().unwrap_or_default();
                match suit(&shelf, document, name, None)?.1.first() {
                    Some(view) => *view,
                    None => return Err(Failure::new("other-no-view")),
                }
            }
        };
        let mut finder = Finder::new(document);
        for (source, key) in key_paths(&view.view) {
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
