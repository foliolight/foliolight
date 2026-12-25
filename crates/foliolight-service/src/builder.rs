// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Making a view. A draft belongs to an open file and is shown with the same
//! commands as any other view, under an id of its own. Nothing is kept until
//! the user saves it.

use crate::failure::{Answer, Failure};
use crate::session::Session;
use crate::{Service, inspect, plain_path, read, shelf};
use foliolight_core::config::write_whole;
use foliolight_core::document::Document;
use foliolight_core::fpath::Path as FPath;
use foliolight_core::pack::{Installed, Shelf, Trust};
use foliolight_core::paths;
use foliolight_core::view::{self, View, add_new, fields_at, humanize, id_from, overlay};
use foliolight_core::yaml_write::{Comments, to_yaml, to_yaml_with};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

/// No real view can have an id like this.
pub const DRAFT: &str = "draft:";
/// A table of every column, for a CSV file without a view.
pub const PLAIN: &str = "plain:csv";

#[derive(Deserialize)]
struct Start {
    /// The view to start from, or nothing for a new one.
    #[serde(default)]
    from: Option<String>,
    /// Add the fields that are new in this file.
    #[serde(default)]
    add: bool,
}

#[derive(Deserialize)]
struct Draft {
    view: Value,
    /// The view this one is a changed copy of.
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    notes: Comments,
}

#[derive(Deserialize)]
struct Save {
    view: Value,
    #[serde(default)]
    base: Option<String>,
    /// Replace the user's own view with this id.
    #[serde(default)]
    replace: bool,
}

#[derive(Deserialize)]
struct Fields {
    source: String,
}

#[derive(Deserialize)]
struct OfView {
    view: String,
}

fn id_of(value: &Value) -> &str {
    let id = value.pointer("/metadata/id").and_then(Value::as_str);
    id.unwrap_or_default()
}

fn mistakes(found: &[foliolight_core::condition::Mistake]) -> Value {
    let each = found.iter();
    each.map(|m| json!({"at": m.at, "message": m.message}))
        .collect()
}

/// Add the fields of this file that the view does not show.
fn with_new(document: &Document, value: &mut Value) -> Answer<usize> {
    let (Some(view), _) = view::parse(value) else {
        return Ok(0);
    };
    let new = view.fits(document)?.new;
    Ok(add_new(document, value, &new)?)
}

impl Service {
    pub(crate) fn builder_call(&self, command: &str, args: Value) -> Answer<Value> {
        match command {
            "ownViews" => return Ok(self.own_views()),
            "removeView" => return self.remove_view(&read::<OfView>(args)?.view),
            _ => {}
        }
        let session = self.session(&args)?;
        match command {
            "draft" => self.draft(&session, &read(args)?),
            "draftShow" => self.show_draft(&session, &read(args)?),
            "draftFields" => {
                let source = read::<Fields>(args)?.source;
                let path =
                    FPath::parse(&source).map_err(|_| Failure::with("bad-request", source))?;
                Ok(json!(fields_at(&*session.document()?, &path)?))
            }
            "draftSave" => self.save_draft(&read(args)?),
            "draftExport" => self.export_draft(&read(args)?),
            _ => Err(Failure::with("unknown-command", command)),
        }
    }

    /// The views a request can use: the installed ones, or the draft.
    pub(crate) fn shelf_for(&self, session: &Session, view: &str) -> Arc<Shelf> {
        if view.starts_with(DRAFT) {
            session.draft(view).unwrap_or_default()
        } else if view == PLAIN {
            session.plain().unwrap_or_default()
        } else if view.starts_with(crate::provided::PREFIX) {
            self.provided_shelf(session)
        } else {
            self.shelf()
        }
    }

    /// Every view as written.
    fn written(&self) -> Vec<Value> {
        let settings = self.state().settings.clone();
        inspect::views_to_build_on(&settings, self.folders.readable())
    }

    fn draft(&self, session: &Session, asked: &Start) -> Answer<Value> {
        let document = session.document()?;
        let name = session.relative.rsplit('/').next().unwrap_or_default();
        let stem = name.split('.').next().unwrap_or(name);
        let Some(from) = &asked.from else {
            let draft = view::infer(&document, &self.free_id(&id_from(stem)), &humanize(stem))?;
            return Ok(json!({
                "view": draft.view, "notes": draft.notes, "partial": draft.partial,
                "base": null, "own": false, "added": 0,
            }));
        };
        let installed = self.shelf();
        let installed = installed
            .get(from)
            .ok_or_else(|| Failure::with("no-view", from))?;
        let written = self.written();
        let found = written.iter().find(|v| id_of(v) == from);
        let found = found.ok_or_else(|| Failure::with("no-view", from))?;
        let others: Vec<&Value> = written.iter().collect();
        let failed = |m: foliolight_core::condition::Mistake| Failure::with("no-view", m.message);
        let mut value = view::whole(found, &others).map_err(failed)?;
        let own = installed.pack.is_none();
        let base = if own {
            // It may be a changed copy itself, and stays one.
            view::base_of(found).map_err(failed)?.map(|b| b.id)
        } else {
            let id = from.rsplit('/').next().unwrap_or_default();
            value["metadata"] = json!({
                "id": self.free_id(&id_from(id)),
                "name": format!("{} (my copy)", installed.view.name),
                "version": "1.0.0",
            });
            Some(from.clone())
        };
        let added = if asked.add {
            with_new(&document, &mut value)?
        } else {
            0
        };
        Ok(json!({
            "view": value, "notes": {}, "partial": false,
            "base": base, "own": own, "added": added,
        }))
    }

    /// An id that no view has yet.
    fn free_id(&self, id: &str) -> String {
        let shelf = self.shelf();
        let data = self.folders.data.as_deref();
        let used = |id: &str| {
            shelf.get(id).is_some() || data.is_some_and(|d| shelf::own_file(d, id).is_some())
        };
        let mut free = id.to_owned();
        let mut number = 1;
        while used(&free) {
            number += 1;
            free = format!("{id}-{number}");
        }
        free
    }

    /// Check a draft, and show it if it has no mistakes.
    fn show_draft(&self, session: &Session, asked: &Draft) -> Answer<Value> {
        let (view, report) = view::parse(&asked.view);
        let text = self.text(&asked.view, asked.base.as_deref(), &asked.notes);
        let id = view.map(|view| {
            let id = format!("{DRAFT}{}", self.next.fetch_add(1, Relaxed));
            session.add_draft(on_its_own(View {
                id: id.clone(),
                ..view
            }));
            id
        });
        Ok(json!({
            "id": id,
            "errors": mistakes(&report.errors),
            "warnings": mistakes(&report.warnings),
            "text": text.0,
            "extends": text.1,
        }))
    }

    /// The file as it would be saved, and whether it builds on another view.
    fn text(&self, value: &Value, base: Option<&str>, notes: &Comments) -> (String, bool) {
        let small = base.and_then(|base| {
            let written = self.written();
            let base = written.iter().find(|v| id_of(v) == base)?;
            overlay(base, value)
        });
        match small {
            Some(small) => (to_yaml(&small), true),
            None => (to_yaml_with(value, notes), false),
        }
    }

    fn save_draft(&self, asked: &Save) -> Answer<Value> {
        let view = without_mistakes(&asked.view)?;
        let (text, extends) = self.text(&asked.view, asked.base.as_deref(), &Comments::new());
        let settings = self.state().settings.clone();
        let data = self.folders.data.as_deref();
        let path = shelf::save_own(&settings, data, &view.id, &text, asked.replace)?;
        self.forget_shelf();
        Ok(json!({"id": view.id, "path": path, "extends": extends}))
    }

    /// Write the whole view to a file, for someone else or for a pack.
    fn export_draft(&self, asked: &Draft) -> Answer<Value> {
        let view = without_mistakes(&asked.view)?;
        let name = view.id.rsplit('/').next().unwrap_or_default();
        let start = self.host.downloads();
        let mut suggested = format!("{name}.view.yaml");
        // Windows keeps some names, such as con, for devices.
        if name.is_empty() || !is_file_name(&suggested) {
            suggested = "view.view.yaml".to_owned();
        }
        let Some(chosen) = self.host.choose_save(&suggested, start.as_deref()) else {
            return Ok(json!({"cancelled": true}));
        };
        let path = self.export_path(&chosen)?;
        let text = to_yaml_with(&asked.view, &asked.notes);
        write_whole(&path, text.as_bytes())
            .map_err(|e| Failure::with("view-not-saved", e.to_string()))?;
        Ok(json!({"path": plain_path(path)}))
    }

    /// Where to write. Never into a library, and never over an open file.
    fn export_path(&self, chosen: &Path) -> Answer<PathBuf> {
        let bad = || Failure::new("export-place");
        let mut name = chosen.file_name().ok_or_else(bad)?.to_owned();
        let has_ending = chosen
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"));
        if !has_ending {
            name.push(".view.yaml");
        }
        if !name.to_str().is_some_and(is_file_name) {
            return Err(bad());
        }
        let folder = chosen.parent().ok_or_else(bad)?.canonicalize()?;
        let path = folder.join(name);
        let (libraries, open) = {
            let state = self.state();
            let open: Vec<PathBuf> = state
                .sessions
                .values()
                .map(|s| s.location.file.clone())
                .collect();
            (state.settings.config.libraries.clone(), open)
        };
        let mut roots = libraries.iter().filter_map(|l| l.path.canonicalize().ok());
        if roots.any(|root| folder.starts_with(root)) {
            return Err(Failure::new("view-in-library"));
        }
        let is_open = |real: PathBuf| {
            let mut open = open.iter().filter_map(|p| p.canonicalize().ok());
            open.any(|p| p == real)
        };
        if path.canonicalize().is_ok_and(is_open) {
            return Err(Failure::new("export-source"));
        }
        // The dialog asked about replacing the name it was given only. A link
        // that leads nowhere is something that exists too.
        if path.symlink_metadata().is_ok() && (!has_ending || path.is_dir()) {
            return Err(bad());
        }
        Ok(path)
    }

    /// The user's own views, with those that have mistakes.
    fn own_views(&self) -> Value {
        let shelf = self.shelf();
        let Some(data) = &self.folders.data else {
            return json!([]);
        };
        let views = shelf::own(data).into_iter().map(|(file, value)| {
            let id = id_of(&value);
            let known = shelf.get(id).filter(|v| v.pack.is_none());
            let mut problems = shelf.problems.iter().filter(|(name, _)| *name == file);
            json!({
                "id": id,
                "file": file,
                "name": known.map_or(&file, |v| &v.view.name),
                "problem": problems.next().map(|(_, m)| m.first().map(|m| &m.message)),
            })
        });
        views.collect()
    }

    /// Delete one of the user's own views. `view` is its id, or the name of its
    /// file when it has mistakes and so no id that can be trusted.
    fn remove_view(&self, view: &str) -> Answer<Value> {
        let missing = || Failure::with("no-view", view);
        let data = self.folders.data.as_deref().ok_or_else(missing)?;
        let mut own = shelf::own(data).into_iter();
        // Views with mistakes may have no id, and none of them was meant.
        if view.is_empty() {
            return Err(missing());
        }
        // Only names that were just listed, so this cannot reach other files.
        let (file, value) = own
            .find(|(file, value)| id_of(value) == view || file == view)
            .ok_or_else(missing)?;
        std::fs::remove_file(data.join(shelf::OWN).join(file))
            .map_err(|e| Failure::with("view-not-saved", e.to_string()))?;
        let mut state = self.state();
        let mut config = state.settings.config.clone();
        // Folders that used it get suggestions again.
        config.schema_bindings.retain(|b| b.schema != id_of(&value));
        self.store(&mut state, config);
        Ok(Value::Null)
    }
}

fn without_mistakes(value: &Value) -> Answer<View> {
    let (view, report) = view::parse(value);
    view.ok_or_else(|| {
        let first = report.errors.into_iter().next();
        Failure::with(
            "view-mistakes",
            first.map(|m| m.message).unwrap_or_default(),
        )
    })
}

/// One name that every system takes as a plain file.
fn is_file_name(name: &str) -> bool {
    paths::segments(name).is_ok_and(|s| s.len() == 1)
}

pub fn on_its_own(view: View) -> Arc<Shelf> {
    let installed = Installed {
        view,
        pack: None,
        trust: Trust::BuiltIn,
    };
    Arc::new(Shelf {
        views: vec![installed],
        ..Shelf::default()
    })
}
