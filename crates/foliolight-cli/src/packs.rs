// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! `pack` and `trust`.

use crate::Setup;
use crate::output::{Outcome, code};
use clap::{Args, Subcommand};
use foliolight_core::pack::{MANIFEST, Trust};
use foliolight_core::pack_folder::{Checked, Reason, Refusal, SIGNATURE, SUMS, gather, sha256};
use foliolight_core::paths::read_small;
use foliolight_core::trust::read_key;
use foliolight_service::Failure;
use foliolight_service::packs::{self, describe};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum Pack {
    /// Check a pack folder without installing it
    Validate { folder: PathBuf },
    /// Write the SHA256SUMS of a pack you are making
    Hash { folder: PathBuf },
    /// Copy a pack to this computer and use its views
    Install(Install),
    /// List the packs
    List,
    /// Check installed and shared packs again
    Verify { id: Option<String> },
    /// Delete an installed pack
    Remove {
        id: String,
        /// Only this version
        #[arg(long)]
        version: Option<String>,
    },
}

#[derive(Args)]
pub struct Install {
    folder: PathBuf,
    /// Trust this minisign public key for the publisher of the pack
    #[arg(long, value_name = "KEY.PUB")]
    trust_key: Option<PathBuf>,
    /// Install it although nothing vouches for it
    #[arg(long)]
    allow_unsigned: bool,
}

#[derive(Subcommand)]
pub enum TrustCommand {
    /// Trust packs of one publisher that are signed with this key
    AddKey {
        key: PathBuf,
        #[arg(long)]
        publisher: String,
    },
    /// Stop trusting a key
    RevokeKey { key_id: String },
    /// Approve this exact pack
    Pin { folder: PathBuf },
}

fn fail(outcome: &mut Outcome, failure: &Failure, at: &str) {
    let detail = &failure.detail;
    let (exit, name, message) = match failure.code.as_str() {
        "pack-invalid" => (code::INVALID, "INVALID_PACK", detail.as_str()),
        "pack-clash" => (code::INVALID, "PACK_CLASH", detail.as_str()),
        "pack-exists" => (
            code::INVALID,
            "PACK_EXISTS",
            "A different pack with this name and version is installed. Remove it first.",
        ),
        "pack-changed" => (code::MISMATCH, "PACK_CHANGED", detail.as_str()),
        "pack-unsigned" => (
            code::MISMATCH,
            "PACK_UNSIGNED",
            "Nothing vouches for this pack. Check where it came from, then use --allow-unsigned.",
        ),
        "pack-revoked" => (
            code::MISMATCH,
            "KEY_REVOKED",
            "This pack is signed with a key that is no longer trusted.",
        ),
        "key-revoked" => (
            code::MISMATCH,
            "KEY_REVOKED",
            "This key was withdrawn. The publisher needs a new one.",
        ),
        "pack-policy" | "trust-policy" => (
            code::DENIED,
            "DENIED_BY_POLICY",
            "Your organization's policy does not allow this.",
        ),
        "no-pack" => (code::NOT_FOUND, "NO_PACK", "No such pack is installed."),
        "no-key" => (code::NOT_FOUND, "NO_KEY", "No such key is trusted."),
        "key-no-match" => (
            code::MISMATCH,
            "KEY_MISMATCH",
            "This pack is not signed with that key. Nothing was installed, and the key is not trusted.",
        ),
        "key-unreadable" => (
            code::INVALID,
            "INVALID_KEY",
            "This is not a minisign public key.",
        ),
        "key-publisher" => (
            code::USAGE,
            "INVALID_PUBLISHER",
            "A publisher is written in small letters, digits and hyphens.",
        ),
        "trust-unreadable" => (
            code::INVALID,
            "INVALID_TRUST_STORE",
            "trust.yaml in the settings folder has mistakes. Nothing was changed.",
        ),
        "settings-not-saved" | "pack-not-saved" => (
            code::NOT_WRITABLE,
            "NOT_WRITABLE",
            "The settings folder cannot be written to.",
        ),
        _ => (code::GENERAL, "FAILED", detail.as_str()),
    };
    outcome.fail(exit, name, message, at);
}

fn refuse(outcome: &mut Outcome, refusal: &Refusal, at: &str) {
    let (exit, name) = match refusal {
        Refusal::Changed(_) => (code::MISMATCH, "PACK_CHANGED"),
        Refusal::Invalid(_) | Refusal::Cloud(_) => (code::INVALID, "INVALID_PACK"),
    };
    for mistake in refusal.mistakes() {
        let place = if mistake.at.is_empty() {
            at.to_owned()
        } else {
            format!("{at}: {}", mistake.at)
        };
        outcome.fail(exit, name, &mistake.message, &place);
    }
}

fn why(checked: &Checked) -> String {
    match checked.reason {
        // The name a key is trusted for, and not what the pack calls itself.
        Reason::Signed => format!("Signature verified: {}.", checked.publisher()),
        Reason::Pinned => "Approved by its hash.".to_owned(),
        Reason::NoSignature => "Not signed. Nothing vouches for who made it.".to_owned(),
        Reason::UnknownKey => {
            "It has a signature, but not by a key that is trusted here for this publisher."
                .to_owned()
        }
        Reason::RevokedKey => "Signed with a key that is no longer trusted.".to_owned(),
    }
}

fn title(checked: &Checked) -> String {
    format!("{} {}", checked.pack.id, checked.pack.version)
}

pub fn run(setup: &Setup, command: &Pack) -> Outcome {
    match command {
        Pack::Validate { folder } => validate(setup, folder),
        Pack::Hash { folder } => hash(folder),
        Pack::Install(args) => install(setup, args),
        Pack::List => list(setup),
        Pack::Verify { id } => verify(setup, id.as_deref()),
        Pack::Remove { id, version } => remove(setup, id, version.as_deref()),
    }
}

/// Where packs and keys are changed.
fn data(setup: &Setup) -> Option<&Path> {
    setup.folders.data.as_deref()
}

/// Look at a folder, or say in the outcome why it cannot be used.
fn look(outcome: &mut Outcome, setup: &Setup, folder: &Path) -> Option<Checked> {
    let shown = folder.display().to_string();
    match packs::look(folder, &setup.settings, setup.folders.readable()) {
        Ok(Ok(checked)) => return Some(checked),
        Ok(Err(refusal)) => refuse(outcome, &refusal, &shown),
        Err(failure) => fail(outcome, &failure, &shown),
    }
    None
}

fn validate(setup: &Setup, folder: &Path) -> Outcome {
    let mut outcome = Outcome::new("pack validate");
    let shown = folder.display().to_string();
    let Some(checked) = look(&mut outcome, setup, folder) else {
        return outcome;
    };
    outcome.data = describe(&checked);
    if checked.reason == Reason::RevokedKey {
        outcome.fail(code::MISMATCH, "KEY_REVOKED", why(&checked), &shown);
    } else {
        outcome.line(format!("{}: no mistakes found", title(&checked)));
        outcome.line(why(&checked));
    }
    outcome
}

fn hash(folder: &Path) -> Outcome {
    let mut outcome = Outcome::new("pack hash");
    let shown = folder.display().to_string();
    let files = match gather(folder) {
        // Without a manifest it is hardly a pack, so leave it alone.
        Ok(files) if !files.contains_key(MANIFEST) => {
            outcome.fail(
                code::INVALID,
                "INVALID_PACK",
                "There is no pack.yaml.",
                &shown,
            );
            return outcome;
        }
        Ok(files) => files,
        Err(refusal) => {
            refuse(&mut outcome, &refusal, &shown);
            return outcome;
        }
    };
    let listed = files
        .iter()
        .filter(|(name, _)| ![SUMS, SIGNATURE].contains(&name.as_str()));
    let lines: Vec<_> = listed
        .map(|(name, bytes)| format!("{}  {name}\n", sha256(bytes)))
        .collect();
    let text = lines.concat();
    let same = files.get(SUMS).is_some_and(|old| *old == text.as_bytes());
    if !same && let Err(error) = std::fs::write(folder.join(SUMS), text) {
        outcome.fail(
            code::NOT_WRITABLE,
            "NOT_WRITABLE",
            error.to_string(),
            &shown,
        );
        return outcome;
    }
    if !same && files.contains_key(SIGNATURE) {
        let message = "The hashes changed, so this signature has to be made again.";
        outcome.warn("SIGNATURE_OUTDATED", message, SIGNATURE);
    }
    outcome.line(format!("{SUMS} lists {} files", lines.len()));
    outcome.data = json!({"files": lines.len(), "changed": !same});
    outcome
}

fn install(setup: &Setup, args: &Install) -> Outcome {
    let mut outcome = Outcome::new("pack install");
    let shown = args.folder.display().to_string();
    let Some(checked) = look(&mut outcome, setup, &args.folder) else {
        return outcome;
    };
    let mut key = None;
    if let Some(file) = &args.trust_key {
        key = key_in(&mut outcome, file);
        if key.is_none() {
            return outcome;
        }
    }
    let sums = Some(checked.sums.as_str());
    let allow = args.allow_unsigned;
    let (settings, key) = (&setup.settings, key.as_deref());
    match packs::install(&args.folder, settings, data(setup), allow, sums, key) {
        Ok(done) => {
            if let (Some(_), Some(id)) = (key, &done.signer) {
                outcome.line(format!("Trusting key {id} for {}", done.publisher()));
            }
            outcome.line(why(&done));
            outcome.line(format!("Installed {}", title(&done)));
            outcome.data = describe(&done);
        }
        Err(failure) => fail(&mut outcome, &failure, &shown),
    }
    outcome
}

fn list(setup: &Setup) -> Outcome {
    let mut outcome = Outcome::new("pack list");
    let bundled = packs::describe_bundled(&setup.settings);
    for pack in &bundled {
        let text = |name: &str| pack[name].as_str().unwrap_or_default().to_owned();
        let off = if pack["active"] == true {
            ""
        } else {
            ", turned off"
        };
        outcome.line(format!(
            "{} {} (built in{off})",
            text("id"),
            text("version")
        ));
    }
    let mut all: Vec<Value> = bundled;
    for found in packs::find(&setup.settings, setup.folders.readable()) {
        let place = found.path.display().to_string();
        let mut value = match &found.result {
            Ok(checked) => {
                let place = if found.installed {
                    "installed"
                } else {
                    "shared"
                };
                let trust = foliolight_service::shelf::trust_word(checked.pack.trust);
                outcome.line(format!("{} ({place}, {trust})", title(checked)));
                describe(checked)
            }
            Err(refusal) => {
                let first = refusal.mistakes().first();
                let message = first.map_or("It cannot be used.", |m| &m.message);
                outcome.warn("BAD_PACK", message, &place);
                packs::mistakes(refusal)
            }
        };
        if let Some(note) = &found.note {
            outcome.line(format!("  Not used: {note}"));
        }
        value["folder"] = json!(place);
        value["installed"] = json!(found.installed);
        value["active"] = json!(found.active);
        value["note"] = json!(found.note);
        all.push(value);
    }
    outcome.data = json!({"packs": all});
    outcome
}

fn verify(setup: &Setup, id: Option<&str>) -> Outcome {
    let mut outcome = Outcome::new("pack verify");
    if let Err(failure) = packs::trusted(&setup.settings, setup.folders.readable()) {
        fail(&mut outcome, &failure, "");
        return outcome;
    }
    let mut checked_all = Vec::new();
    let mut seen = 0;
    for found in packs::find(&setup.settings, setup.folders.readable()) {
        // A damaged pack may not say who it is, but its folder does.
        let is_it = |id: &str| match &found.result {
            Ok(checked) => checked.pack.id == id,
            Err(_) => found.path.parent().is_some_and(|p| p.ends_with(id)),
        };
        if id.is_some_and(|id| !is_it(id)) {
            continue;
        }
        seen += 1;
        let place = found.path.display().to_string();
        match &found.result {
            Ok(checked) => {
                outcome.line(format!("{}: unchanged", title(checked)));
                if checked.pack.trust != Trust::Unsigned {
                    outcome.line(format!("  {}", why(checked)));
                } else if checked.reason != Reason::RevokedKey {
                    if found.installed && !setup.settings.trust.allow_unsigned {
                        let message = "Your organization allows only signed or approved packs.";
                        outcome.fail(code::DENIED, "DENIED_BY_POLICY", message, &place);
                    } else {
                        outcome.warn("PACK_UNSIGNED", &why(checked), &place);
                    }
                }
                if checked.reason == Reason::RevokedKey {
                    outcome.fail(code::MISMATCH, "KEY_REVOKED", why(checked), &place);
                }
                checked_all.push(describe(checked));
            }
            Err(refusal) => refuse(&mut outcome, refusal, &place),
        }
    }
    match id {
        Some(id) if seen == 0 => fail(&mut outcome, &Failure::new("no-pack"), id),
        None if seen == 0 => outcome.line("There are no packs besides the built-in ones."),
        _ => {}
    }
    outcome.data = json!({"packs": checked_all});
    outcome
}

fn remove(setup: &Setup, id: &str, version: Option<&str>) -> Outcome {
    let mut outcome = Outcome::new("pack remove");
    match packs::remove(id, version, data(setup)) {
        Ok(count) => {
            let versions = if count == 1 { "version" } else { "versions" };
            outcome.line(format!("Removed {count} {versions} of {id}"));
            outcome.data = json!({"id": id, "removed": count});
        }
        Err(failure) => fail(&mut outcome, &failure, id),
    }
    outcome
}

/// The key in a file, or why there is none.
fn key_in(outcome: &mut Outcome, file: &Path) -> Option<String> {
    let shown = file.display().to_string();
    let text = read_small(file, 10_000).ok();
    let text = text.and_then(|bytes| String::from_utf8(bytes).ok());
    let key = text.as_deref().and_then(read_key);
    if key.is_none() {
        if file.exists() {
            fail(outcome, &Failure::new("key-unreadable"), &shown);
        } else {
            outcome.fail(
                code::NOT_FOUND,
                "NOT_FOUND",
                "There is nothing there.",
                &shown,
            );
        }
    }
    key
}

fn add_key(setup: &Setup, outcome: &mut Outcome, file: &Path, publisher: &str) {
    let shown = file.display().to_string();
    let Some(key) = key_in(outcome, file) else {
        return;
    };
    match packs::add_key(&key, publisher, &setup.settings, data(setup)) {
        Ok(id) => {
            outcome.line(format!("Trusting key {id} for {publisher}"));
            outcome.data = json!({"keyId": id, "publisher": publisher});
        }
        Err(failure) => fail(outcome, &failure, &shown),
    }
}

pub fn trust(setup: &Setup, command: &TrustCommand) -> Outcome {
    match command {
        TrustCommand::AddKey { key, publisher } => {
            let mut outcome = Outcome::new("trust add-key");
            add_key(setup, &mut outcome, key, publisher);
            outcome
        }
        TrustCommand::RevokeKey { key_id } => {
            let mut outcome = Outcome::new("trust revoke-key");
            let id = key_id.to_uppercase();
            match packs::revoke_key(&id, &setup.settings, data(setup)) {
                Ok(()) => {
                    outcome.line(format!("Key {id} is no longer trusted"));
                    outcome.data = json!({"keyId": id});
                }
                Err(failure) => fail(&mut outcome, &failure, &id),
            }
            outcome
        }
        TrustCommand::Pin { folder } => {
            let mut outcome = Outcome::new("trust pin");
            match packs::pin(folder, &setup.settings, data(setup)) {
                Ok(checked) => {
                    outcome.line(format!("Approved {}", title(&checked)));
                    outcome.data = describe(&checked);
                }
                Err(failure) => {
                    fail(&mut outcome, &failure, &folder.display().to_string());
                }
            }
            outcome
        }
    }
}
