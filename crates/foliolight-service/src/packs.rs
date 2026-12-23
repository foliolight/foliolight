// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Packs from outside the program: installed ones, and ones in shared folders.
//! Every one is checked again each time the views are loaded.

use crate::failure::{Answer, Failure};
use crate::shelf;
use crate::tables::now;
use foliolight_core::config::{Loaded, write_whole};
use foliolight_core::dates::to_iso;
use foliolight_core::pack::{MANIFEST, Pack, Trust};
use foliolight_core::pack_folder::{Checked, Reason, Refusal, check};
use foliolight_core::paths::segments;
use foliolight_core::trust::{self, Key, KeyStatus, Pinned, TrustStore, key_id};
use foliolight_core::view::is_id;
use semver::Version;
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The folder of installed packs, inside the settings folder.
pub const FOLDER: &str = "packs";
/// Folders looked at in one place, so a wrong choice cannot take forever.
const MAX_LISTED: usize = 200;
const MAX_TRUST: u64 = 1024 * 1024;

/// A pack found on this computer or in a shared folder.
pub struct Found {
    pub path: PathBuf,
    /// Installed, and not only in a shared folder.
    pub installed: bool,
    pub result: Result<Checked, Refusal>,
    /// Its views are offered.
    pub active: bool,
    /// Why it is not, when nothing is wrong with the pack itself.
    pub note: Option<String>,
}

pub fn app_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version::new(0, 0, 0))
}

/// Who the user trusts, and who the administrator does.
///
/// # Errors
/// When the user's own list is there and cannot be read.
pub fn own_trust(data: Option<&Path>) -> Answer<TrustStore> {
    let Some(path) = data.map(|d| d.join(trust::FILE)) else {
        return Ok(TrustStore::default());
    };
    trust::load(&path, MAX_TRUST).map_err(|()| Failure::new("trust-unreadable"))
}

pub fn trusted(settings: &Loaded, data: Option<&Path>) -> TrustStore {
    let mut own = own_trust(data).unwrap_or_default();
    if !settings.trust.allow_user_keys {
        // What the user withdrew still counts, what they added does not.
        own.keys.retain(|k| k.status == KeyStatus::Revoked);
        own.pinned_packs.clear();
    }
    settings.trust.preseed.clone().and(own)
}

fn save_trust(data: Option<&Path>, store: &TrustStore) -> Answer<()> {
    let data = data.ok_or_else(|| Failure::new("settings-not-saved"))?;
    let failed = |e: std::io::Error| Failure::with("settings-not-saved", e.to_string());
    std::fs::create_dir_all(data).map_err(failed)?;
    write_whole(&data.join(trust::FILE), store.to_yaml().as_bytes()).map_err(failed)
}

fn folders_in(path: &Path) -> Vec<PathBuf> {
    let Ok(list) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let is_folder = |p: &PathBuf| {
        let hidden = p
            .file_name()
            .is_none_or(|n| n.to_string_lossy().starts_with('.'));
        !hidden && p.symlink_metadata().is_ok_and(|m| m.is_dir())
    };
    let mut found: Vec<_> = list
        .take(MAX_LISTED)
        .flatten()
        .map(|e| e.path())
        .filter(is_folder)
        .collect();
    found.sort();
    found
}

/// Every place that may hold a pack, and whether it is installed there.
fn places(settings: &Loaded, data: Option<&Path>) -> Vec<(PathBuf, bool)> {
    let mut found = Vec::new();
    let root = data.map(|d| d.join(FOLDER));
    for publisher in root.iter().flat_map(|r| folders_in(r)) {
        for name in folders_in(&publisher) {
            found.extend(folders_in(&name).into_iter().map(|p| (p, true)));
        }
    }
    for shared in &settings.config.packs.drop_folders {
        // Without a manifest it is some other folder, and nobody's mistake.
        let packs = folders_in(shared).into_iter();
        let packs = packs.filter(|p| p.join(MANIFEST).is_file());
        found.extend(packs.map(|p| (p, false)));
    }
    found
}

fn views_of(packs: &[Pack]) -> Vec<&Value> {
    packs.iter().flat_map(Pack::views).collect()
}

/// Check a folder, with everything that is wrong with it.
pub fn look(folder: &Path, settings: &Loaded, data: Option<&Path>) -> Result<Checked, Refusal> {
    let bundled = shelf::bundled();
    let store = trusted(settings, data);
    check(folder, &store, &app_version(), &views_of(&bundled))
}

/// Every pack from outside, with the ones in use marked.
pub fn find(settings: &Loaded, data: Option<&Path>) -> Vec<Found> {
    let places = places(settings, data);
    if places.is_empty() {
        return Vec::new();
    }
    let bundled = shelf::bundled();
    let others = views_of(&bundled);
    let store = trusted(settings, data);
    let app = app_version();
    let mut found: Vec<Found> = places
        .into_iter()
        .map(|(path, installed)| Found {
            result: check(&path, &store, &app, &others),
            path,
            installed,
            active: false,
            note: None,
        })
        .collect();
    // Installed before shared, then the newest version of each.
    found.sort_by_cached_key(|f| {
        let sound = f.result.as_ref().ok();
        let version = sound.map(|c| Reverse(c.pack.version.clone()));
        (sound.map(|c| c.pack.id.clone()), version, !f.installed)
    });
    let mut used: Vec<Pack> = bundled;
    for at in &mut found {
        let Ok(checked) = &at.result else { continue };
        let pack = &checked.pack;
        let unsigned = pack.trust == Trust::Unsigned;
        at.note = if unsigned && !settings.trust.allow_unsigned {
            Some("Your organization allows only signed or approved packs.".to_owned())
        } else if checked.reason == Reason::RevokedKey {
            Some("It is signed with a key that is no longer trusted.".to_owned())
        } else if used.iter().any(|u| u.id == pack.id) {
            Some("Another copy or a newer version is in use.".to_owned())
        } else if unsigned && !at.installed {
            // Anyone who can write to the folder could have put it there.
            Some(
                "Nothing vouches for this pack, so it is not used until you install it.".to_owned(),
            )
        } else {
            clash(pack, &used)
        };
        at.active = at.note.is_none();
        if at.active {
            used.push(pack.clone());
        }
    }
    found
}

/// What this pack defines that another one already does.
fn clash(pack: &Pack, others: &[Pack]) -> Option<String> {
    let id = |v: &Value| {
        v.pointer("/metadata/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let views: BTreeSet<_> = pack.views().filter_map(id).collect();
    for other in others.iter().filter(|o| o.id != pack.id) {
        if let Some(same) = other.views().filter_map(id).find(|v| views.contains(v)) {
            return Some(format!("{} already has a view called {same}.", other.name));
        }
        if let Some(same) = pack.format_clash(other) {
            return Some(format!("{} already describes {same}.", other.name));
        }
    }
    None
}

/// The packs to use, beside the ones in the program.
pub fn active(settings: &Loaded, data: Option<&Path>) -> Vec<Pack> {
    let found = find(settings, data).into_iter().filter(|f| f.active);
    found
        .filter_map(|f| f.result.ok())
        .map(|c| c.pack)
        .collect()
}

fn reason(reason: Reason) -> &'static str {
    match reason {
        Reason::Signed => "signed",
        Reason::Pinned => "approved",
        Reason::NoSignature => "no-signature",
        Reason::UnknownKey => "unknown-key",
        Reason::RevokedKey => "revoked-key",
    }
}

pub fn describe(checked: &Checked) -> Value {
    let pack = &checked.pack;
    json!({
        "id": pack.id,
        "name": pack.name,
        "version": pack.version.to_string(),
        "description": pack.description,
        "publisher": pack.publisher,
        "trust": shelf::trust_word(pack.trust),
        "reason": reason(checked.reason),
        "sha256sums": checked.sums,
        "views": pack.views().filter_map(|v| v.pointer("/metadata/name")).collect::<Vec<_>>(),
        "formats": pack.formats.iter().map(|f| &f.name).collect::<Vec<_>>(),
    })
}

pub fn mistakes(refusal: &Refusal) -> Value {
    let each = refusal.mistakes().iter().take(20);
    let list: Vec<_> = each
        .map(|m| json!({"at": m.at, "message": m.message}))
        .collect();
    json!({"changed": matches!(refusal, Refusal::Changed(_)), "mistakes": list})
}

/// A refusal as a failure, with its first reason.
fn refused(refusal: &Refusal) -> Failure {
    let code = match refusal {
        Refusal::Changed(_) => "pack-changed",
        Refusal::Invalid(_) => "pack-invalid",
    };
    let first = refusal.mistakes().first();
    let detail = first.map(|m| format!("{}: {}", m.at, m.message));
    Failure::with(code, detail.unwrap_or_default())
}

/// Check a folder without installing it.
pub fn examine(folder: &Path, settings: &Loaded, data: Option<&Path>) -> Answer<Checked> {
    look(folder, settings, data).map_err(|r| refused(&r))
}

/// Copy a pack into the settings folder. Only bytes that were checked are
/// written. `expected` is the pack the user agreed to.
pub fn install(
    folder: &Path,
    settings: &Loaded,
    data: Option<&Path>,
    allow_unsigned: bool,
    expected: Option<&str>,
) -> Answer<Checked> {
    let root = data.ok_or_else(|| Failure::new("settings-not-saved"))?;
    let checked = examine(folder, settings, data)?;
    if expected.is_some_and(|sums| sums != checked.sums) {
        return Err(Failure::new("pack-changed"));
    }
    let pack = &checked.pack;
    if checked.reason == Reason::RevokedKey {
        return Err(Failure::with("pack-revoked", &pack.id));
    }
    if pack.trust == Trust::Unsigned {
        if !settings.trust.allow_unsigned {
            return Err(Failure::with("pack-policy", &pack.id));
        }
        if !allow_unsigned {
            return Err(Failure::with("pack-unsigned", &pack.id));
        }
    }
    let mut others = shelf::bundled();
    others.extend(active(settings, data));
    if let Some(problem) = clash(pack, &others) {
        return Err(Failure::with("pack-clash", problem));
    }
    let failed = |e: std::io::Error| Failure::with("pack-not-saved", e.to_string());
    if segments(&format!("{}/{}", pack.id, pack.version)).is_err() {
        // `con`, for one, cannot be a folder on Windows.
        return Err(Failure::with("pack-invalid", &pack.id));
    }
    let name = root.join(FOLDER).join(&pack.id);
    let place = name.join(pack.version.to_string());
    if place.symlink_metadata().is_ok() {
        let same = examine(&place, settings, data).is_ok_and(|c| c.sums == checked.sums);
        return if same {
            Ok(checked)
        } else {
            Err(Failure::with(
                "pack-exists",
                format!("{} {}", pack.id, pack.version),
            ))
        };
    }
    // Written beside its place and renamed, so half a pack is never found.
    let partial = name.join(format!(".partial-{}", std::process::id()));
    let written = (|| {
        for (file, bytes) in &checked.files {
            let to = partial.join(file);
            std::fs::create_dir_all(to.parent().unwrap_or(&partial))?;
            std::fs::write(to, bytes)?;
        }
        std::fs::rename(&partial, &place)
    })();
    if written.is_err() {
        let _ = std::fs::remove_dir_all(&partial);
    }
    written.map_err(failed)?;
    Ok(checked)
}

/// Delete an installed pack: one version, or all of them.
pub fn remove(id: &str, version: Option<&str>, data: Option<&Path>) -> Answer<usize> {
    let missing = || Failure::with("no-pack", id);
    let root = data.ok_or_else(missing)?;
    if !is_id(id) || id.starts_with("builtin:") {
        return Err(missing());
    }
    let name = root.join(FOLDER).join(id);
    // Only names that were just listed, so this cannot reach other folders.
    let wanted = |p: &PathBuf| version.is_none_or(|v| p.file_name().is_some_and(|n| n == v));
    let found: Vec<_> = folders_in(&name).into_iter().filter(wanted).collect();
    if found.is_empty() {
        return Err(missing());
    }
    for path in &found {
        std::fs::remove_dir_all(path)
            .map_err(|e| Failure::with("pack-not-saved", e.to_string()))?;
    }
    // Gone too once they are empty.
    let _ = std::fs::remove_dir(&name);
    let _ = name.parent().map(std::fs::remove_dir);
    Ok(found.len())
}

fn may_change(settings: &Loaded) -> Answer<()> {
    if settings.trust.allow_user_keys {
        Ok(())
    } else {
        Err(Failure::new("trust-policy"))
    }
}

/// Trust a publisher's key. Returns its ID.
pub fn add_key(
    public_key: &str,
    publisher: &str,
    settings: &Loaded,
    data: Option<&Path>,
) -> Answer<String> {
    may_change(settings)?;
    let id = key_id(public_key).ok_or_else(|| Failure::new("key-unreadable"))?;
    if !is_id(&format!("{publisher}/x")) {
        return Err(Failure::with("key-publisher", publisher));
    }
    let mut store = own_trust(data)?;
    let known = store
        .keys
        .iter()
        .chain(&settings.trust.preseed.keys)
        .find(|k| k.key_id == id && k.publisher == publisher);
    match known.map(|k| k.status) {
        Some(KeyStatus::Active) => return Ok(id),
        // Coming back from this takes a new key.
        Some(KeyStatus::Revoked) => return Err(Failure::with("key-revoked", id)),
        None => {}
    }
    store.keys.push(Key {
        publisher: publisher.to_owned(),
        key_id: id.clone(),
        public_key: public_key.to_owned(),
        added_at: to_iso(now()),
        status: KeyStatus::Active,
    });
    save_trust(data, &store)?;
    Ok(id)
}

/// Stop trusting a key, wherever it was added. Always allowed.
pub fn revoke_key(id: &str, settings: &Loaded, data: Option<&Path>) -> Answer<()> {
    let mut store = own_trust(data)?;
    let from_policy = settings.trust.preseed.keys.iter();
    for key in from_policy.filter(|k| k.key_id == id) {
        if !store.keys.contains(key) {
            store.keys.push(key.clone());
        }
    }
    let mut found = false;
    for key in store.keys.iter_mut().filter(|k| k.key_id == id) {
        key.status = KeyStatus::Revoked;
        found = true;
    }
    if !found {
        return Err(Failure::with("no-key", id));
    }
    save_trust(data, &store)
}

/// Approve this exact pack.
pub fn pin(folder: &Path, settings: &Loaded, data: Option<&Path>) -> Answer<Checked> {
    may_change(settings)?;
    let checked = examine(folder, settings, data)?;
    let mut store = own_trust(data)?;
    let pin = Pinned {
        id: checked.pack.id.clone(),
        version: checked.pack.version.to_string(),
        sha256sums: checked.sums.clone(),
    };
    if !store.pinned_packs.contains(&pin) {
        store.pinned_packs.push(pin);
        save_trust(data, &store)?;
    }
    examine(folder, settings, data)
}

/// The packs that ship with the program, for the same list.
pub fn describe_bundled(settings: &Loaded) -> Vec<Value> {
    let each = shelf::bundled().into_iter();
    let each = each.map(|pack| {
        let enabled = settings.config.is_pack_enabled(&pack.id);
        let mut names = BTreeMap::new();
        for view in pack.views() {
            let name = view.pointer("/metadata/name");
            names.insert(name.map(Value::to_string), name.cloned());
        }
        json!({
            "id": pack.id,
            "name": pack.name,
            "version": pack.version.to_string(),
            "description": pack.description,
            "publisher": pack.publisher,
            "trust": "built-in",
            "active": enabled,
            "views": names.into_values().collect::<Vec<_>>(),
        })
    });
    each.collect()
}
