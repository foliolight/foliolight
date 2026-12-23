// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Who may vouch for a pack: publishers' keys, and packs approved by hash.

use crate::pack::read_value;
use crate::yaml_write::to_yaml;
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

pub const API_VERSION: &str = "foliolight/trust/v1";
pub const FILE: &str = "trust.yaml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum KeyStatus {
    #[default]
    Active,
    Revoked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    /// The only publisher this key can vouch for.
    pub publisher: String,
    pub key_id: String,
    pub public_key: String,
    #[serde(default)]
    pub added_at: String,
    #[serde(default)]
    pub status: KeyStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pinned {
    pub id: String,
    pub version: String,
    /// The SHA-256 of the pack's list of hashes.
    pub sha256sums: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrustStore {
    pub keys: Vec<Key>,
    pub pinned_packs: Vec<Pinned>,
}

/// What a signature says, given the keys that are trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Trusted,
    /// Signed with a key nobody here trusts for this publisher.
    UnknownKey,
    /// Signed with a key that was withdrawn.
    Revoked,
    /// Made with a trusted key, for other content. The pack was changed.
    Broken,
    /// Not a signature at all.
    Unreadable,
}

/// The ID minisign prints for a key: eight bytes, last one first.
pub fn key_id(public_key: &str) -> Option<String> {
    PublicKey::from_base64(public_key).ok()?;
    let mut bits = 0u32;
    let mut count = 0;
    let mut bytes = Vec::new();
    for c in public_key.bytes().take(16) {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    let id = bytes.get(2..10)?;
    Some(id.iter().rev().map(|b| format!("{b:02X}")).collect())
}

/// The key in a `.pub` file, which has a comment line before it, or alone.
pub fn read_key(text: &str) -> Option<String> {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let mut keys = lines.filter(|l| key_id(l).is_some());
    let key = keys.next()?;
    keys.next().is_none().then(|| key.to_owned())
}

/// The store in a file, or an empty one when there is no file.
///
/// # Errors
/// When there is something that cannot be read as a trust store.
#[allow(clippy::result_unit_err)]
pub fn load(path: &Path, most: u64) -> Result<TrustStore, ()> {
    match path.metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(TrustStore::default()),
        Ok(meta) if meta.is_file() && meta.len() <= most => {}
        _ => return Err(()),
    }
    let bytes = std::fs::read(path).map_err(|_| ())?;
    let value = read_value(FILE, &bytes).map_err(|_| ())?;
    TrustStore::read(&value).ok_or(())
}

impl TrustStore {
    /// `None` when the content is not a trust store. An entry that cannot be
    /// read makes the whole store unusable, so a mistake never adds trust.
    pub fn read(value: &Value) -> Option<Self> {
        if value.get("apiVersion")?.as_str()? != API_VERSION {
            return None;
        }
        let store: Self = serde_json::from_value(value.clone()).ok()?;
        let sound = |k: &Key| key_id(&k.public_key).as_deref() == Some(k.key_id.as_str());
        store.keys.iter().all(sound).then_some(store)
    }

    pub fn to_yaml(&self) -> String {
        to_yaml(&json!({
            "apiVersion": API_VERSION,
            "kind": "TrustStore",
            "keys": self.keys,
            "pinnedPacks": self.pinned_packs,
        }))
    }

    /// Everything both stores vouch for. A key withdrawn in either is
    /// withdrawn.
    #[must_use]
    pub fn and(mut self, other: Self) -> Self {
        for key in other.keys {
            let same = |k: &&mut Key| k.key_id == key.key_id && k.publisher == key.publisher;
            match self.keys.iter_mut().find(same) {
                Some(known) if key.status == KeyStatus::Revoked => known.status = key.status,
                Some(_) => {}
                None => self.keys.push(key),
            }
        }
        for pin in other.pinned_packs {
            if !self.pinned_packs.contains(&pin) {
                self.pinned_packs.push(pin);
            }
        }
        self
    }

    pub fn is_pinned(&self, id: &str, version: &str, sums: &str) -> bool {
        self.pinned_packs
            .iter()
            .any(|p| p.id == id && p.version == version && p.sha256sums.eq_ignore_ascii_case(sums))
    }

    /// Whether `signature` over `content` is by a key trusted for `publisher`.
    pub fn verify(&self, publisher: &str, content: &[u8], signature: &str) -> Verdict {
        let Ok(signature) = Signature::decode(signature) else {
            return Verdict::Unreadable;
        };
        let mut verdict = Verdict::UnknownKey;
        for key in &self.keys {
            let Ok(public) = PublicKey::from_base64(&key.public_key) else {
                continue;
            };
            let found = public.verify(content, &signature, false);
            let revoked = key.status == KeyStatus::Revoked;
            match found {
                Ok(()) if revoked => return Verdict::Revoked,
                Ok(()) if key.publisher == publisher => verdict = Verdict::Trusted,
                Ok(()) => {}
                Err(minisign_verify::Error::UnexpectedKeyId) => {}
                // The signature names this key, and does not fit it.
                Err(_) if !revoked && key.publisher == publisher => return Verdict::Broken,
                Err(_) => {}
            }
        }
        verdict
    }
}
