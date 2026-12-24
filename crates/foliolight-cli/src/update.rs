// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! `update check`: ask whether there is a newer version, when that is on.
//! `update verify`: check a downloaded release without any network.

use crate::Setup;
use crate::commands::cannot_open;
use crate::output::{Outcome, code};
use clap::{Args, Subcommand};
use foliolight_core::paths::read_small;
use foliolight_core::trust::{Key, KeyStatus, TrustStore, Verdict, key_id, read_key};
use foliolight_service::{hashes, updates};
use serde_json::json;
use std::path::{Path, PathBuf};

/// The public keys releases are signed with: the one in use and the next one.
/// Empty until the project has a signing key.
const RELEASE_KEYS: [&str; 0] = [];
/// The name the keys are kept under while they are compared.
const RELEASES: &str = "foliolight";
const MAX_SMALL: u64 = 1024 * 1024;

#[derive(Subcommand)]
pub enum Update {
    /// Ask GitHub whether there is a newer version. Only when updates.check is on
    Check {
        /// Exit with 10 when there is one
        #[arg(long)]
        exit_code: bool,
    },
    /// Check a downloaded release. Works without a network
    Verify(Verify),
}

#[derive(Args)]
pub struct Verify {
    zip: PathBuf,
    /// The list of hashes. SHA256SUMS next to the file without this
    #[arg(long, value_name = "SHA256SUMS")]
    sums: Option<PathBuf>,
    /// The signature of the list. The list with .minisig added without this
    #[arg(long, value_name = "MINISIG")]
    sig: Option<PathBuf>,
    /// A release key you got from the project, instead of the built-in ones
    #[arg(long, value_name = "KEY.PUB")]
    key: Option<PathBuf>,
}

pub fn check(setup: &Setup, exit_code: bool) -> Outcome {
    let mut outcome = Outcome::new("update check");
    let data = setup.folders.data.as_deref();
    let found = updates::check(
        &setup.settings.config,
        data,
        &mut updates::Kept::default(),
        updates::LATEST,
        true,
    );
    let own = env!("CARGO_PKG_VERSION");
    let problem = found["problem"].as_str().map(|code| match code {
        "update-none" => "There is no release to compare with yet",
        "update-proxy" => "The proxy in the settings cannot be used",
        "update-unreadable" => {
            "The answer could not be read. Something on the network may have changed it"
        }
        "update-refused" => "GitHub did not give an answer",
        _ => "GitHub could not be reached",
    });
    if found["state"] == "off" {
        let message = "Update checks are off. Turn them on with: config set updates.check true";
        outcome.fail(code::DENIED, "UPDATES_OFF", message, "");
    } else if let Some(problem) = problem {
        outcome.fail(code::GENERAL, "UPDATE_UNKNOWN", problem, "");
    } else if let Some(version) = found["version"].as_str() {
        outcome.line(format!("Foliolight {version} is available. This is {own}"));
        outcome.line(updates::PAGE);
        if exit_code {
            outcome.exit = code::UPDATE;
        }
    } else {
        outcome.line(format!("Foliolight {own} is up to date"));
    }
    outcome.data = found;
    outcome
}

fn read(outcome: &mut Outcome, path: &Path) -> Option<Vec<u8>> {
    let bytes = read_small(path, MAX_SMALL);
    bytes
        .map_err(|error| cannot_open(outcome, path, &error))
        .ok()
}

fn keys(outcome: &mut Outcome, args: &Verify) -> Option<Vec<String>> {
    let Some(path) = &args.key else {
        return Some(RELEASE_KEYS.iter().map(|k| (*k).to_owned()).collect());
    };
    let bytes = read(outcome, path)?;
    let key = std::str::from_utf8(&bytes).ok().and_then(read_key);
    if key.is_none() {
        let shown = path.display().to_string();
        let message = "This is not a minisign public key";
        outcome.fail(code::INVALID, "INVALID_KEY", message, &shown);
    }
    key.map(|k| vec![k])
}

/// The version in a name such as `foliolight-1.2.0-windows-x64.zip`, or in
/// `foliolight-1.2.0-rc.1-windows-x64.zip`.
fn version(name: &str) -> Option<&str> {
    let (version, _) = name.strip_prefix("foliolight-")?.split_once("-windows-")?;
    let numbers = version.split('-').next()?;
    let is_one =
        numbers.split('.').count() == 3 && numbers.split('.').all(|n| n.parse::<u32>().is_ok());
    is_one.then_some(version)
}

pub fn verify(args: &Verify) -> Outcome {
    let mut outcome = Outcome::new("update verify");
    let shown = args.zip.display().to_string();
    let sums = args
        .sums
        .clone()
        .unwrap_or_else(|| args.zip.with_file_name("SHA256SUMS"));
    let signature = args.sig.clone().unwrap_or_else(|| {
        let mut name = sums.clone().into_os_string();
        name.push(".minisig");
        name.into()
    });
    let actual = match hashes::hash(&args.zip, 256) {
        Ok(hash) => hash,
        Err(error) => {
            cannot_open(&mut outcome, &args.zip, &error);
            return outcome;
        }
    };
    let Some(list) = read(&mut outcome, &sums) else {
        return outcome;
    };
    // From the same bytes the signature is compared with.
    let entries = hashes::entries(&list);
    let name = args.zip.file_name().unwrap_or_default().to_string_lossy();
    let listed: Vec<_> = entries.iter().filter(|(n, _)| **n == *name).collect();
    // A name that is there twice could say two things.
    let [(_, expected)] = listed[..] else {
        let message = "The list of hashes does not name this file once";
        outcome.fail(code::NOT_FOUND, "NOT_LISTED", message, &shown);
        return outcome;
    };
    let same = actual.eq_ignore_ascii_case(expected);
    let version = version(&name);
    outcome.data = json!({
        "file": shown, "sha256": actual, "matches": same, "signed": false, "key": null,
        "version": version,
    });
    if !same {
        let message = "SHA-256 does not match the list. Do not use this file";
        outcome.fail(code::MISMATCH, "HASH_MISMATCH", message, &shown);
        return outcome;
    }
    outcome.line(format!("SHA-256 matches {}", sums.display()));

    // Whoever changed the file could have changed the list too, so without a
    // signature nothing is settled.
    let Some(keys) = keys(&mut outcome, args) else {
        return outcome;
    };
    if keys.is_empty() {
        let message = "This build has no release key, so the signature was not checked. \
                       Give the key of the project with --key";
        outcome.fail(code::MISMATCH, "NO_RELEASE_KEY", message, "");
        return outcome;
    }
    let Some(signed) = read(&mut outcome, &signature) else {
        return outcome;
    };
    let signed = String::from_utf8_lossy(&signed);
    let good = keys.iter().find(|key| {
        let trusted = Key {
            publisher: RELEASES.into(),
            key_id: key_id(key).unwrap_or_default(),
            public_key: (*key).clone(),
            added_at: String::new(),
            status: KeyStatus::Active,
        };
        let store = TrustStore {
            keys: vec![trusted],
            ..TrustStore::default()
        };
        store.verify(RELEASES, &list, &signed) == Verdict::Trusted
    });
    let Some(key) = good else {
        let shown = signature.display().to_string();
        let message = "The signature is not from the release key. Do not use this file";
        outcome.fail(code::MISMATCH, "BAD_SIGNATURE", message, &shown);
        return outcome;
    };
    let id = key_id(key).unwrap_or_default();
    outcome.line(format!("The signature is from the release key {id}"));
    if let Some(version) = version {
        outcome.line(format!("Version {version}"));
    }
    outcome.data["signed"] = json!(true);
    outcome.data["key"] = json!(id);
    outcome
}
