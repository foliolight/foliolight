// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Views a provider ships with its package, as a pack in a folder named
//! `foliolight-views`. They are offered, and used only when someone chooses
//! one, because anyone who can write to the folder could have put them there.

use crate::Service;
use crate::failure::Answer;
use crate::libraries::{LOOSE, Place};
use crate::packs::{self, Offer};
use crate::session::Session;
use foliolight_core::archive::Archive;
use foliolight_core::condition::Mistake;
use foliolight_core::library::{VIEWS_FOLDER, is_cloud_only};
use foliolight_core::pack::{Pack, Shelf};
use foliolight_core::pack_folder::{Checked, Refusal, gather_archive, gather_kept};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, PoisonError};

/// Starts the id of a view from a package, so that it cannot be taken for an
/// installed one, and a folder cannot be bound to it.
pub const PREFIX: &str = "provider:";

/// The pack found with a file.
pub struct Provided {
    /// Where it is in the library.
    pub folder: String,
    pub pack: Result<Offered, (String, Option<String>)>,
}

pub struct Offered {
    pub name: String,
    pub publisher: String,
    /// The name a key is trusted for.
    pub namespace: String,
    pub trust: &'static str,
    /// Its views, and what recognizes the files they are for.
    pub shelf: Arc<Shelf>,
}

type Files = Result<BTreeMap<String, Vec<u8>>, Refusal>;

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |p| p.0)
}

fn refusal(message: &str) -> Files {
    Err(Refusal::Invalid(vec![Mistake {
        at: String::new(),
        message: message.to_owned(),
    }]))
}

/// The nearest views folder inside the archive the file is in. An error means
/// the archive cannot be looked in, so whether it has one is not known.
fn in_archive(session: &Session) -> Result<Option<(String, Files)>, ()> {
    let Some(inside) = session.location.inside.as_deref() else {
        return Ok(None);
    };
    let file = &session.location.file;
    // Reading an archive in the cloud would download all of it.
    let kept = std::fs::metadata(file).is_ok_and(|m| !is_cloud_only(&m));
    let archive = kept.then(|| Archive::open(file).ok()).flatten();
    let mut archive = archive.ok_or(())?;
    let outside = session.relative.strip_suffix(inside).ok_or(())?;
    let mut folder = parent(inside);
    loop {
        // Capitals do not matter, as on Windows and macOS.
        let names = archive.called(folder, VIEWS_FOLDER);
        let views = names.first().map(|name| join(folder, name));
        // A plain file of that name is not a folder of views.
        let views = views.filter(|v| names.len() > 1 || archive.size_of(v).is_none());
        if let Some(views) = views {
            let files = if names.len() > 1 {
                refusal("Two folders here have this name.")
            } else {
                gather_archive(&mut archive, &views, &foliolight_core::Limits::default())
            };
            let found = join(outside.trim_end_matches('/'), &views);
            return Ok(Some((found, files)));
        }
        if folder.is_empty() {
            return Ok(None);
        }
        folder = parent(folder);
    }
}

fn is_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_symlink())
}

/// The nearest views folder on disk, from the folder of the file up to the
/// folder of its system.
fn on_disk(session: &Session, place: &Place) -> Option<(String, Files)> {
    let relative = match &session.location.inside {
        Some(inside) => session.relative.strip_suffix(inside)?.trim_end_matches('/'),
        None => &session.relative,
    };
    let mut folder = parent(relative);
    // A file opened on its own is alone in the folder that stands for it.
    let top = if session.library.starts_with(LOOSE) {
        0
    } else {
        place.rules.system_depth
    };
    let depth = |f: &str| f.split('/').filter(|n| !n.is_empty()).count();
    let top = top.min(depth(folder));
    loop {
        let views = join(folder, VIEWS_FOLDER);
        match place.resolve(&views) {
            Ok(path) if path.is_dir() => return Some((views, gather_kept(&path))),
            // A link that may not be followed. Looking further up would put
            // another pack in the place of this one.
            Err(_) if is_link(&place.root.join(&views)) => {
                return Some((views, refusal("Links are not allowed in a pack.")));
            }
            _ => {}
        }
        if depth(folder) <= top {
            return None;
        }
        folder = parent(folder);
    }
}

impl Service {
    /// The pack that came with this file, checked again after the settings or
    /// the installed packs change.
    pub(crate) fn provided(&self, session: &Session) -> Option<Arc<Provided>> {
        let mut kept = session
            .provided
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let changes = self.state().shelf_changes;
        if let Some((at, found)) = &*kept
            && *at == changes
        {
            return found.clone();
        }
        let found = self.find_provided(session).ok().flatten().map(Arc::new);
        *kept = Some((changes, found.clone()));
        found
    }

    fn find_provided(&self, session: &Session) -> Answer<Option<Provided>> {
        let place = self.place(&session.library)?;
        let found = match in_archive(session) {
            Ok(found) => found.or_else(|| on_disk(session, &place)),
            Err(()) => None,
        };
        let Some((folder, files)) = found else {
            return Ok(None);
        };
        let (_, installed) = self.built();
        let settings = self.state().settings.clone();
        let data = self.folders.readable();
        let pack = match packs::offer(files, &settings, data, &installed) {
            Offer::InUse => return Ok(None),
            Offer::Refused(reason, detail) => Err((reason, detail)),
            Offer::Ready(checked, beside) => Ok(offered(*checked, beside)),
        };
        Ok(Some(Provided { folder, pack }))
    }

    /// The views of the pack that came with this file.
    pub(crate) fn provided_shelf(&self, session: &Session) -> Arc<Shelf> {
        let found = self.provided(session);
        let pack = found.as_ref().and_then(|p| p.pack.as_ref().ok());
        pack.map_or_else(Arc::default, |p| Arc::clone(&p.shelf))
    }
}

fn offered(checked: Checked, beside: Vec<Pack>) -> Offered {
    let namespace = checked.publisher().to_owned();
    // Part of each id, so that a changed pack is never taken for the one that
    // was chosen.
    let which: String = checked.sums.chars().take(12).collect();
    let Checked { pack, .. } = checked;
    let (name, publisher) = (pack.name.clone(), pack.publisher.clone());
    let trust = crate::shelf::trust_word(pack.trust);
    // Only this pack is read again. The others are there to be built on.
    let others = packs::views_of(&beside);
    let mut shelf = Shelf::building_on(std::slice::from_ref(&pack), &[], &others);
    for installed in &mut shelf.views {
        installed.view.id = format!("{PREFIX}{which}:{}", installed.view.id);
    }
    Offered {
        name,
        publisher,
        namespace,
        trust,
        shelf: Arc::new(shelf),
    }
}
