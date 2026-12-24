// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Packs from outside the program: installed ones, and ones in shared folders.
//! Every one is checked again each time the views are loaded.

use crate::failure::{Answer, Failure};
use crate::shelf::{self, Outside};
use crate::tables::now;
use foliolight_core::condition::Mistake;
use foliolight_core::config::{Loaded, write_whole};
use foliolight_core::dates::to_iso;
use foliolight_core::pack::{MANIFEST, Pack, Trust};
use foliolight_core::pack_folder::{
    Checked, Reason, Refusal, SIGNATURE, check, check_files, gather,
};
use foliolight_core::paths::segments;
use foliolight_core::trust::{self, Key, KeyStatus, Pinned, TrustStore, key_id};
use foliolight_core::view::is_id;
use semver::Version;
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The folder of installed packs, inside the settings folder.
pub const FOLDER: &str = "packs";
/// Folders looked at in one place, so a wrong choice cannot take forever.
const MAX_LISTED: usize = 200;
const MAX_TRUST: u64 = 1024 * 1024;
/// Packs from outside that are looked at in all.
const MAX_FOUND: usize = 200;
/// Shared folders not checked after this time are left out.
const SHARED_TIME: Duration = Duration::from_secs(10);
/// The notes of a pack, shown in the list.
pub const README: &str = "docs/README.md";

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

/// # Errors
/// When the user's own list cannot be read. It may name withdrawn keys, so
/// going on without it could trust one of them again.
pub fn trusted(settings: &Loaded, data: Option<&Path>) -> Answer<TrustStore> {
    let own = own_trust(data)?;
    Ok(combined(settings, own))
}

fn combined(settings: &Loaded, mut own: TrustStore) -> TrustStore {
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

pub(crate) fn views_of(packs: &[Pack]) -> Vec<&Value> {
    packs.iter().flat_map(Pack::views).collect()
}

/// Views an outside pack may build on: those of built-in packs in use.
fn in_use(settings: &Loaded) -> Vec<Pack> {
    let mut packs = shelf::bundled();
    packs.retain(|p| settings.config.is_pack_enabled(&p.id));
    packs
}

/// Check a folder, with everything that is wrong with it.
///
/// # Errors
/// When it is not known who is trusted. What is wrong with the pack is in
/// the answer.
pub fn look(
    folder: &Path,
    settings: &Loaded,
    data: Option<&Path>,
) -> Answer<Result<Checked, Refusal>> {
    let store = trusted(settings, data)?;
    Ok(look_with(folder, settings, &store))
}

fn look_with(folder: &Path, settings: &Loaded, store: &TrustStore) -> Result<Checked, Refusal> {
    let others = in_use(settings);
    check(folder, store, &app_version(), &views_of(&others))
}

/// Every pack from outside, with the ones in use marked.
pub fn find(settings: &Loaded, data: Option<&Path>) -> Vec<Found> {
    let places = places(settings, data);
    if places.is_empty() {
        return Vec::new();
    }
    let bundled = shelf::bundled();
    let enabled = in_use(settings);
    let others = views_of(&enabled);
    let trusted = trusted(settings, data);
    let store = trusted.as_ref().ok().cloned().unwrap_or_default();
    let app = app_version();
    let started = Instant::now();
    let mut found = Vec::new();
    for (path, installed) in places.into_iter().take(MAX_FOUND) {
        let result = if !installed && started.elapsed() > SHARED_TIME {
            Err(Refusal::Invalid(vec![Mistake {
                at: String::new(),
                message: "The shared folder is too slow, so this was not checked.".to_owned(),
            }]))
        } else {
            check(&path, &store, &app, &others)
        };
        let result = result.map(|mut checked| {
            // Many packs together must not fill the memory.
            checked.files.retain(|name, _| name == README);
            checked
        });
        found.push(Found {
            path,
            installed,
            result,
            active: false,
            note: None,
        });
    }
    // The newest version of each first, and installed before shared.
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
        at.note = if trusted.is_err() {
            Some("The list of trusted keys has mistakes, so no pack is used.".to_owned())
        } else if unsigned && !settings.trust.allow_unsigned {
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

/// What to do with a pack a provider shipped with its package.
pub enum Offer {
    /// It may be chosen. `beside` holds the other packs in use.
    Ready(Box<Checked>, Vec<Pack>),
    /// This very pack is in use already, so there is nothing to offer.
    InUse,
    /// Why it cannot be chosen, and what is wrong where.
    Refused(String, Option<String>),
}

/// The rules for a pack in a shared folder, except that an unsigned one may be
/// chosen, because nothing uses it until someone does.
pub fn offer(
    files: Result<BTreeMap<String, Vec<u8>>, Refusal>,
    settings: &Loaded,
    data: Option<&Path>,
    installed: &Outside,
) -> Offer {
    let refused = |reason: &str| Offer::Refused(reason.to_owned(), None);
    let Ok(store) = trusted(settings, data) else {
        return refused("The list of trusted keys has mistakes, so no pack is used.");
    };
    let mut beside = in_use(settings);
    let others = views_of(&beside);
    let checked = match files.and_then(|f| check_files(f, &store, &app_version(), &others)) {
        Ok(checked) => checked,
        Err(refusal) => {
            let reason = match refusal {
                Refusal::Changed(_) => "Its files were changed after its publisher listed them.",
                Refusal::Invalid(_) => "It has mistakes.",
                Refusal::Cloud(_) => "It is in the cloud, and was not downloaded to look at it.",
            };
            let first = refusal.mistakes().first();
            let detail = first.map(|m| {
                let at = if m.at.is_empty() { "" } else { ": " };
                format!("{}{at}{}", m.at, m.message)
            });
            return Offer::Refused(reason.to_owned(), detail);
        }
    };
    if checked.reason == Reason::RevokedKey {
        return refused("It is signed with a key that is no longer trusted.");
    }
    if checked.pack.trust == Trust::Unsigned && !settings.trust.allow_unsigned {
        return refused("Your organization allows only signed or approved packs.");
    }
    if installed.iter().any(|(sums, _)| *sums == checked.sums) {
        return Offer::InUse;
    }
    // A pack switched off still keeps its names.
    let mut taken = shelf::bundled();
    for (_, pack) in installed {
        if pack.id != checked.pack.id {
            beside.push(pack.clone());
            taken.push(pack.clone());
        } else if checked.pack.trust == Trust::Unsigned {
            // Anyone can give a pack any name. Only a key or an approval
            // shows that it comes from the same hand.
            return refused(
                "A pack with the same name is installed, and nothing vouches that this one is from the same publisher.",
            );
        }
    }
    match clash(&checked.pack, &taken) {
        Some(problem) => Offer::Refused(problem, None),
        None => Offer::Ready(Box::new(checked), beside),
    }
}

/// The packs to use, beside the ones in the program.
pub fn active(settings: &Loaded, data: Option<&Path>) -> Outside {
    let found = find(settings, data).into_iter().filter(|f| f.active);
    found
        .filter_map(|f| f.result.ok())
        .map(|c| (c.sums, c.pack))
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
        // What a key vouches for is this name, not the one shown above.
        "namespace": checked.publisher(),
        "keyId": checked.signer,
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
        Refusal::Invalid(_) | Refusal::Cloud(_) => "pack-invalid",
    };
    let first = refusal.mistakes().first();
    let detail = first.map(|m| format!("{}: {}", m.at, m.message));
    Failure::with(code, detail.unwrap_or_default())
}

/// Check a folder without installing it.
pub fn examine(folder: &Path, settings: &Loaded, data: Option<&Path>) -> Answer<Checked> {
    look(folder, settings, data)?.map_err(|r| refused(&r))
}

/// Copy a pack into the settings folder. Only bytes that were checked are
/// written. `expected` is the pack the user agreed to. With `key`, that key is
/// trusted for the publisher from now on, if the pack is signed with it.
pub fn install(
    folder: &Path,
    settings: &Loaded,
    data: Option<&Path>,
    allow_unsigned: bool,
    expected: Option<&str>,
    key: Option<&str>,
) -> Answer<Checked> {
    let root = data.ok_or_else(|| Failure::new("settings-not-saved"))?;
    let mut checked = examine(folder, settings, data)?;
    let mut with_key = None;
    if let Some(key) = key {
        let (store, id) = adding(key, checked.publisher(), settings, data)?;
        checked = look_with(folder, settings, &combined(settings, store.clone()))
            .map_err(|r| refused(&r))?;
        if checked.reason != Reason::Signed || checked.signer.as_ref() != Some(&id) {
            return Err(Failure::with("key-no-match", id));
        }
        with_key = Some(store);
    }
    let keep_key = || with_key.map_or(Ok(()), |store| save_trust(data, &store));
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
    others.extend(active(settings, data).into_iter().map(|o| o.1));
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
        // The signature is not in the list of hashes, so it is left out here.
        // The copy may be there without one, or with an old one.
        let there = gather(&place).unwrap_or_default();
        let content = |files: &BTreeMap<String, Vec<u8>>| {
            let mut files = files.clone();
            files.remove(SIGNATURE);
            files
        };
        if content(&there) != content(&checked.files) {
            return Err(Failure::with(
                "pack-exists",
                format!("{} {}", pack.id, pack.version),
            ));
        }
        if let Some(new) = checked.files.get(SIGNATURE)
            && there.get(SIGNATURE) != Some(new)
        {
            write_whole(&place.join(SIGNATURE), new).map_err(failed)?;
        }
        keep_key()?;
        return Ok(checked);
    }
    // Written beside its place and renamed, so half a pack is never found.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let partial = name.join(format!(".partial-{}-{number}", std::process::id()));
    let written = (|| {
        // Left over from a crash, by a process that had the same number.
        if partial.symlink_metadata().is_ok() {
            std::fs::remove_dir_all(&partial)?;
        }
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
    keep_key()?;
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
    // A link here could lead to folders of someone else.
    let real = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_dir());
    if !real(&name) || !name.parent().is_some_and(real) {
        return Err(missing());
    }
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

/// The user's list with this key in it, not saved yet, and the ID of the key.
fn adding(
    public_key: &str,
    publisher: &str,
    settings: &Loaded,
    data: Option<&Path>,
) -> Answer<(TrustStore, String)> {
    may_change(settings)?;
    let id = key_id(public_key).ok_or_else(|| Failure::new("key-unreadable"))?;
    if !is_id(&format!("{publisher}/x")) {
        return Err(Failure::with("key-publisher", publisher));
    }
    let mut store = own_trust(data)?;
    // Coming back from this takes a new key, for every publisher.
    if store.is_revoked(&id) || settings.trust.preseed.is_revoked(&id) {
        return Err(Failure::with("key-revoked", id));
    }
    let key = Key {
        publisher: publisher.to_owned(),
        key_id: id.clone(),
        public_key: public_key.to_owned(),
        added_at: to_iso(now()),
        status: KeyStatus::Active,
    };
    let mut known = store.keys.iter().chain(&settings.trust.preseed.keys);
    if !known.any(|k| k.is(&key)) {
        store.keys.push(key);
    }
    Ok((store, id))
}

/// Trust a publisher's key. Returns its ID.
pub fn add_key(
    public_key: &str,
    publisher: &str,
    settings: &Loaded,
    data: Option<&Path>,
) -> Answer<String> {
    let (store, id) = adding(public_key, publisher, settings, data)?;
    if store != own_trust(data)? {
        save_trust(data, &store)?;
    }
    Ok(id)
}

/// Stop trusting a key, wherever it was added. Always allowed.
pub fn revoke_key(id: &str, settings: &Loaded, data: Option<&Path>) -> Answer<()> {
    let mut store = own_trust(data)?;
    let from_policy = settings.trust.preseed.keys.iter();
    for key in from_policy.filter(|k| k.key_id == id) {
        if !store.keys.iter().any(|k| k.is(key)) {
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
    let mut checked = examine(folder, settings, data)?;
    if checked.reason == Reason::RevokedKey {
        return Err(Failure::with("pack-revoked", &checked.pack.id));
    }
    let mut store = own_trust(data)?;
    let pin = Pinned {
        id: checked.pack.id.clone(),
        version: checked.pack.version.to_string(),
        sha256sums: checked.sums.clone(),
        key_id: checked.signer.clone(),
    };
    if !store.pinned_packs.contains(&pin) {
        store.pinned_packs.push(pin);
        save_trust(data, &store)?;
    }
    // Not read again, so the answer is about what was approved.
    if checked.reason != Reason::Signed {
        checked.reason = Reason::Pinned;
        checked.pack.trust = Trust::Pinned;
    }
    Ok(checked)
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
