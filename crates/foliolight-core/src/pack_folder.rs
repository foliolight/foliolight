// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Packs in folders. Everything in the folder is checked before any of it is
//! used: names, kinds and sizes of files, their hashes, and who signed them.

use crate::Limits;
use crate::archive::Archive;
use crate::condition::Mistake;
use crate::detect::SchemaSet;
use crate::library::is_cloud_only;
use crate::pack::{self, Files, MANIFEST, Pack, Trust};
use crate::paths::segments;
use crate::trust::{self, TrustStore, Verdict};
use crate::view;
use semver::{Version, VersionReq};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, Metadata};
use std::io::{Read, Seek};
use std::path::Path;

pub const SUMS: &str = "SHA256SUMS";
pub const SIGNATURE: &str = "SHA256SUMS.minisig";

const MAX_TOTAL: u64 = 5 * 1024 * 1024;
const MAX_FILES: usize = 200;
const MAX_VIEW: u64 = 1024 * 1024;
const MAX_DEPTH: usize = 4;
const VIEW_API: &str = "foliolight/view-schema/v1";
/// Names only the project itself may use.
const RESERVED: [&str; 3] = ["builtin", "foliolight", "local"];

/// Why a pack has the trust it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Signed,
    Pinned,
    NoSignature,
    UnknownKey,
    RevokedKey,
}

/// A pack that passed every check, with the bytes that were checked.
#[derive(Debug)]
pub struct Checked {
    pub pack: Pack,
    pub reason: Reason,
    /// The SHA-256 of its list of hashes, which names this exact pack.
    pub sums: String,
    pub files: BTreeMap<String, Vec<u8>>,
    /// The key its signature says it was made with, trusted or not.
    pub signer: Option<String>,
}

impl Checked {
    /// The part of its id that keys are trusted for. The name of the
    /// publisher is only what the pack says.
    pub fn publisher(&self) -> &str {
        self.pack.id.split('/').next().unwrap_or("")
    }
}

/// Why a pack was turned away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The content does not match its hashes or its signature.
    Changed(Vec<Mistake>),
    Invalid(Vec<Mistake>),
    /// Looking at it would download it, so it was not looked at.
    Cloud(Vec<Mistake>),
}

impl Refusal {
    pub fn mistakes(&self) -> &[Mistake] {
        match self {
            Self::Changed(all) | Self::Invalid(all) | Self::Cloud(all) => all,
        }
    }
}

fn mistake(at: &str, message: &str) -> Mistake {
    Mistake {
        at: at.to_owned(),
        message: message.to_owned(),
    }
}

fn invalid(at: &str, message: &str) -> Refusal {
    Refusal::Invalid(vec![mistake(at, message)])
}

pub fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_allowed(name: &str) -> bool {
    let file = name.rsplit('/').next().unwrap_or(name);
    let extension = file.rsplit_once('.').map(|(_, e)| e);
    name == SUMS
        || name == SIGNATURE
        || matches!(
            extension,
            Some("yaml" | "yml" | "json" | "md" | "txt" | "png")
        )
}

fn unreadable(at: &str) -> Refusal {
    invalid(at, "This could not be read.")
}

fn cloud(at: &str) -> Refusal {
    let message = "This is in the cloud, and reading it would download it.";
    Refusal::Cloud(vec![mistake(at, message)])
}

/// Open a file, if it is still the one that was looked at. Someone who can
/// write to the folder could have put a link in its place since.
fn open_seen(path: &Path, seen: &Metadata) -> Option<File> {
    let file = File::open(path).ok()?;
    let now = file.metadata().ok()?;
    #[cfg(unix)]
    let same = {
        use std::os::unix::fs::MetadataExt;
        (now.dev(), now.ino()) == (seen.dev(), seen.ino())
    };
    #[cfg(not(unix))]
    let same = now.len() == seen.len();
    (now.is_file() && same).then_some(file)
}

/// The files of a pack as they are read, held against the rules for them.
#[derive(Default)]
struct Gathering {
    files: BTreeMap<String, Vec<u8>>,
    /// Names that differ only in case are one file on Windows.
    names: BTreeSet<String>,
    total: u64,
}

impl Gathering {
    /// The name in the pack of a file or folder, if it may be there.
    fn name(&mut self, prefix: &str, file: &str) -> Result<String, Refusal> {
        let name = format!("{prefix}{file}");
        if file.starts_with('.') || segments(file).is_err() {
            return Err(invalid(&name, "This name is not allowed in a pack."));
        }
        if !self.names.insert(name.to_lowercase()) {
            return Err(invalid(&name, "Two files have this name."));
        }
        if self.names.len() > MAX_FILES * 2 {
            return Err(invalid("", "A pack can have at most 200 files."));
        }
        Ok(name)
    }

    fn check_depth(name: &str, depth: usize) -> Result<(), Refusal> {
        if depth >= MAX_DEPTH {
            return Err(invalid(name, "Folders can be at most 4 deep."));
        }
        Ok(())
    }

    /// Asked before a file is opened.
    fn allowed(name: &str) -> Result<(), Refusal> {
        if !is_allowed(name) {
            let message = "This kind of file is not allowed in a pack.";
            return Err(invalid(name, message));
        }
        Ok(())
    }

    fn file(&mut self, name: String, content: impl Read) -> Result<(), Refusal> {
        let mut bytes = Vec::new();
        let left = MAX_TOTAL - self.total;
        content
            .take(left + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| unreadable(&name))?;
        if bytes.len() as u64 > left {
            return Err(invalid("", "A pack can have at most 5 MB."));
        }
        self.total += bytes.len() as u64;
        self.files.insert(name, bytes);
        if self.files.len() > MAX_FILES {
            return Err(invalid("", "A pack can have at most 200 files."));
        }
        Ok(())
    }
}

/// Read every file of a pack folder, or say what does not belong in one.
pub fn gather(folder: &Path) -> Result<BTreeMap<String, Vec<u8>>, Refusal> {
    gather_with(folder, true)
}

/// The same, but never a file that reading would download.
pub fn gather_kept(folder: &Path) -> Result<BTreeMap<String, Vec<u8>>, Refusal> {
    gather_with(folder, false)
}

fn gather_with(folder: &Path, download: bool) -> Result<BTreeMap<String, Vec<u8>>, Refusal> {
    let top = folder.symlink_metadata().map_err(|_| unreadable(""))?;
    if !top.is_dir() {
        return Err(invalid("", "A pack is a folder."));
    }
    if !download && is_cloud_only(&top) {
        return Err(cloud(""));
    }
    let mut found = Gathering::default();
    let mut waiting = vec![(folder.to_path_buf(), String::new(), 1)];
    while let Some((path, prefix, depth)) = waiting.pop() {
        for entry in std::fs::read_dir(&path).map_err(|_| unreadable(&prefix))? {
            let entry = entry.map_err(|_| unreadable(&prefix))?;
            let raw = entry.file_name();
            let Some(file) = raw.to_str() else {
                return Err(invalid(&prefix, "A file name here is not plain text."));
            };
            let name = found.name(&prefix, file)?;
            let meta = entry
                .path()
                .symlink_metadata()
                .map_err(|_| unreadable(&name))?;
            // Links, and on Windows junctions, are neither.
            if !meta.is_dir() && !meta.is_file() {
                return Err(invalid(&name, "Links are not allowed in a pack."));
            }
            // Listing a folder in the cloud can download it too.
            if !download && is_cloud_only(&meta) {
                return Err(cloud(&name));
            }
            if meta.is_dir() {
                Gathering::check_depth(&name, depth)?;
                waiting.push((entry.path(), format!("{name}/"), depth + 1));
                continue;
            }
            Gathering::allowed(&name)?;
            let content = open_seen(&entry.path(), &meta).ok_or_else(|| unreadable(&name))?;
            found.file(name, content)?;
        }
    }
    Ok(found.files)
}

/// Read every file of a pack folder that is inside a zip archive.
pub fn gather_archive<R: Read + Seek>(
    archive: &mut Archive<R>,
    folder: &str,
    limits: &Limits,
) -> Result<BTreeMap<String, Vec<u8>>, Refusal> {
    if archive.lacks(folder) {
        let message = "The archive holds something here that a pack may not have: a link, a name that is not safe, or two files with one name.";
        return Err(invalid("", message));
    }
    let mut found = Gathering::default();
    let mut waiting = vec![(folder.to_owned(), String::new(), 1)];
    while let Some((path, prefix, depth)) = waiting.pop() {
        for item in archive.list(&path) {
            let name = found.name(&prefix, &item.name)?;
            if item.is_folder {
                Gathering::check_depth(&name, depth)?;
                waiting.push((item.path, format!("{name}/"), depth + 1));
                continue;
            }
            Gathering::allowed(&name)?;
            let content = archive.stream(&item.path, limits);
            let content = content.map_err(|_| unreadable(&name))?;
            found.file(name, content)?;
        }
    }
    Ok(found.files)
}

/// Compare every file with the list of hashes, both ways.
fn compare(files: &BTreeMap<String, Vec<u8>>) -> Result<String, Refusal> {
    let sums = files
        .get(SUMS)
        .ok_or_else(|| invalid(SUMS, "This file is missing."))?;
    let text = std::str::from_utf8(sums).map_err(|_| invalid(SUMS, "This is not plain text."))?;
    let mut listed = BTreeSet::new();
    let mut wrong = Vec::new();
    let text = text.trim_start_matches('\u{feff}');
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let parts = line.split_once([' ', '\t']);
        let is_hash = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
        let Some((hash, name)) = parts.filter(|(h, _)| is_hash(h)) else {
            return Err(invalid(SUMS, "Each line needs a hash and a file name."));
        };
        let name = name.trim_start().trim_start_matches('*');
        let name = name.trim_start_matches("./").replace('\\', "/");
        match files.get(&name) {
            Some(bytes) if sha256(bytes).eq_ignore_ascii_case(hash) => {}
            Some(_) => wrong.push(mistake(&name, "This file was changed after it was listed.")),
            None => wrong.push(mistake(&name, "This file is listed and missing.")),
        }
        if !listed.insert(name) {
            return Err(invalid(SUMS, "A file is listed twice."));
        }
    }
    for name in files.keys() {
        if name != SUMS && name != SIGNATURE && !listed.contains(name) {
            wrong.push(mistake(name, "This file is not in the list of hashes."));
        }
    }
    if wrong.is_empty() {
        Ok(sha256(sums))
    } else {
        Err(Refusal::Changed(wrong))
    }
}

/// Rules for packs from outside that the ones in the program do not need.
fn check_manifest(manifest: &Value, app: &Version) -> Vec<Mistake> {
    let mut found = Vec::new();
    let mut fail =
        |at: &str, message: &str| found.push(mistake(&format!("{MANIFEST}{at}"), message));
    let text = |at: &str| manifest.pointer(at).and_then(Value::as_str).unwrap_or("");
    if text("/kind") != "SchemaPack" {
        fail("/kind", "Write SchemaPack here.");
    }
    let id = text("/metadata/id");
    let publisher = id.split('/').next().unwrap_or("");
    if !view::is_id(id) || id.starts_with("builtin:") || segments(id).is_err() {
        fail(
            "/metadata/id",
            "Write the id like publisher/name, with small letters, digits and dashes.",
        );
    } else if RESERVED.contains(&publisher) {
        fail("/metadata/id", "This publisher name is reserved.");
    }
    for part in [
        "/metadata/name",
        "/metadata/license",
        "/metadata/publisher/name",
    ] {
        if text(part).trim().is_empty() {
            fail(part, "This is missing.");
        }
    }
    if text("/requires/viewSchemaApi") != VIEW_API {
        fail(
            "/requires/viewSchemaApi",
            "The views of this pack are for another version of Foliolight.",
        );
    }
    if let Some(range) = manifest.pointer("/requires/foliolight") {
        match range.as_str().and_then(|r| VersionReq::parse(r).ok()) {
            Some(range) if range.matches(app) => {}
            Some(_) => fail(
                "/requires/foliolight",
                "This pack is for another version of Foliolight.",
            ),
            None => fail(
                "/requires/foliolight",
                "Write a range like >=1.0.0, <2.0.0.",
            ),
        }
    }
    found
}

/// Check a folder and everything in it. `app` is the version of Foliolight,
/// and `others` are views this pack may build on.
pub fn check(
    folder: &Path,
    store: &TrustStore,
    app: &Version,
    others: &[&Value],
) -> Result<Checked, Refusal> {
    check_files(gather(folder)?, store, app, others)
}

/// The same for files that were already read.
pub fn check_files(
    files: BTreeMap<String, Vec<u8>>,
    store: &TrustStore,
    app: &Version,
    others: &[&Value],
) -> Result<Checked, Refusal> {
    let sums = compare(&files)?;
    let borrowed: Files<'_> = files.iter().map(|(n, b)| (n.clone(), &b[..])).collect();
    let mut pack = pack::read(&borrowed, Trust::Unsigned).map_err(Refusal::Invalid)?;
    let views: BTreeSet<&str> = pack.view_files().map(|(name, _)| name).collect();
    for (name, bytes) in &borrowed {
        // Published structures can be larger than a view.
        let is_view = views.contains(name.as_str()) || name == MANIFEST;
        if is_view && bytes.len() as u64 > MAX_VIEW {
            return Err(invalid(name, "This file can be at most 1 MB."));
        }
    }
    let manifest = borrowed.get(MANIFEST).copied().unwrap_or_default();
    let manifest = pack::read_value(MANIFEST, manifest).map_err(|m| Refusal::Invalid(vec![m]))?;
    let mut mistakes = check_manifest(&manifest, app);
    let mut structures = SchemaSet::default();
    for structure in pack.structures() {
        structures.add(structure.clone());
    }
    for (i, format) in pack.formats.iter().enumerate() {
        let known = structures.format(&format.schema_id, &format.id, &format.name);
        if known.is_none() {
            let at = format!("{MANIFEST}/formats/{i}/file");
            let message = "Foliolight cannot recognize files by this. It has to be a .json file that lists its top-level fields.";
            mistakes.push(mistake(&at, message));
        }
    }
    let own: Vec<&Value> = pack.views().chain(others.iter().copied()).collect();
    let mut ids = BTreeSet::new();
    for (file, value) in pack.view_files() {
        let id = value.pointer("/metadata/id").and_then(Value::as_str);
        if !ids.insert(id) {
            mistakes.push(mistake(file, "Two views of this pack have the same id."));
        }
        let found = match view::whole(value, &own) {
            Ok(whole) => view::parse(&whole).1.errors,
            Err(problem) => vec![problem],
        };
        let each = found.into_iter();
        mistakes.extend(each.map(|m| mistake(&format!("{file}{}", m.at), &m.message)));
    }
    if !mistakes.is_empty() {
        return Err(Refusal::Invalid(mistakes));
    }
    let list = files.get(SUMS).map(Vec::as_slice).unwrap_or_default();
    let publisher = pack.id.split('/').next().unwrap_or("");
    let signature = files.get(SIGNATURE);
    let signature = signature.map(|s| String::from_utf8_lossy(s));
    let signer = signature.as_deref().and_then(trust::signer);
    let verdict = signature.map(|s| store.verify(publisher, list, &s));
    let reason = match verdict {
        Some(Verdict::Broken) => {
            let message =
                "The signature does not fit this pack. It was changed after it was signed.";
            return Err(Refusal::Changed(vec![mistake(SIGNATURE, message)]));
        }
        Some(Verdict::Unreadable) => {
            return Err(invalid(SIGNATURE, "This is not a minisign signature."));
        }
        Some(Verdict::Trusted) => Reason::Signed,
        // A withdrawn key outweighs an approval made before it.
        Some(Verdict::Revoked) => Reason::RevokedKey,
        Some(Verdict::UnknownKey) | None => {
            match store.pin(&pack.id, &pack.version.to_string(), &sums) {
                Some(pin) if pin.key_id.as_ref().is_some_and(|k| store.is_revoked(k)) => {
                    Reason::RevokedKey
                }
                Some(_) => Reason::Pinned,
                None if signer.is_some() => Reason::UnknownKey,
                None => Reason::NoSignature,
            }
        }
    };
    pack.trust = match reason {
        Reason::Signed => Trust::Signed,
        Reason::Pinned => Trust::Pinned,
        _ => Trust::Unsigned,
    };
    Ok(Checked {
        pack,
        reason,
        sums,
        files,
        signer,
    })
}
