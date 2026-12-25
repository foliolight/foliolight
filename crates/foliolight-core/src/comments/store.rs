// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The comments file. What this version does not know in it is kept.

use super::anchor::Anchor;
use crate::Limits;
use crate::parsers::yaml::{self, Warning};
use crate::yaml_write::to_yaml;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};

pub const API_VERSION: &str = "foliolight/comments/v1";
const KIND: &str = "CommentStore";
/// Characters in one comment.
pub const MAX_TEXT: usize = 20_000;
/// The size of a comments file at most.
pub const MAX_BYTES: usize = 20 * 1024 * 1024;
const MAX_COMMENTS: usize = 20_000;
/// Files remembered for each comment.
const MAX_SEEN: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Open,
    Resolved,
    AcceptedRisk,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    Low,
    Moderate,
    High,
}

/// How a comment did in one file, when someone last worked on it there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub file: String,
    pub sha256: String,
    pub state: String,
    pub at: String,
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub anchor: Anchor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen_in: Vec<Seen>,
    #[serde(default)]
    pub author: String,
    pub created: String,
    pub updated: String,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub text: String,
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl Comment {
    /// Remember how it did in a file, in place of what was known of that file.
    pub fn saw(&mut self, seen: Seen) {
        self.seen_in.retain(|s| s.file != seen.file);
        self.seen_in.push(seen);
        let extra = self.seen_in.len().saturating_sub(MAX_SEEN);
        self.seen_in.drain(..extra);
    }
}

/// What the folder is. For people only: the folder itself is what counts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    #[serde(default)]
    pub csp: String,
    #[serde(default)]
    pub document_type: String,
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Store {
    pub scope: Scope,
    pub comments: Vec<Comment>,
    pub more: Map<String, Value>,
}

/// Why a comments file is left alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError {
    pub message: String,
}

fn wrong(message: impl Into<String>) -> StoreError {
    StoreError {
        message: message.into(),
    }
}

impl Store {
    /// Read a comments file. One entry that cannot be understood makes the
    /// whole file unusable, because writing it again would lose that entry.
    ///
    /// # Errors
    /// Says what is wrong, without quoting the file.
    pub fn read(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() > MAX_BYTES {
            return Err(wrong("The file is too large."));
        }
        let tree = yaml::parse(bytes, &Limits::default())
            .map_err(|e| wrong(format!("There is a mistake on line {}.", e.line)))?;
        // Saving again would keep only what was read.
        if let Some(warning) = tree.warnings.first() {
            return Err(wrong(match warning {
                Warning::DuplicateKey { line, .. } => {
                    format!("A name is used twice, the second time on line {line}.")
                }
                Warning::MoreDocuments { line } => {
                    format!("Something else follows the comments on line {line}.")
                }
                Warning::InvalidText => "Some of the text is not UTF-8.".into(),
            }));
        }
        if let Some(line) = yaml::first_tag(bytes) {
            return Err(wrong(format!("There is a YAML tag on line {line}.")));
        }
        let Value::Object(mut top) = tree.to_json() else {
            return Err(wrong("This is not a comments file."));
        };
        let version = top.shift_remove("apiVersion");
        let kind = top.shift_remove("kind");
        if version != Some(json!(API_VERSION)) || kind != Some(json!(KIND)) {
            return Err(wrong(
                "This is not a comments file, or a newer Foliolight wrote it.",
            ));
        }
        let scope = match top.shift_remove("scope") {
            Some(scope) => serde_json::from_value(scope)
                .map_err(|_| wrong("The scope of the file is not understood."))?,
            None => Scope::default(),
        };
        let entries = match top.shift_remove("comments") {
            Some(Value::Array(entries)) => entries,
            None | Some(Value::Null) => Vec::new(),
            Some(_) => return Err(wrong("The comments are not a list.")),
        };
        if entries.len() > MAX_COMMENTS {
            return Err(wrong("There are too many comments."));
        }
        let mut comments = Vec::with_capacity(entries.len());
        let mut ids = HashSet::new();
        for (i, entry) in entries.into_iter().enumerate() {
            let number = i + 1;
            let comment: Comment = serde_json::from_value(entry)
                .map_err(|_| wrong(format!("Comment {number} is not understood.")))?;
            if comment.id.is_empty() || !ids.insert(comment.id.clone()) {
                return Err(wrong(format!("Comment {number} has no id of its own.")));
            }
            let excerpt = comment.excerpt.as_deref().unwrap_or_default();
            let too_long = |t: &str| t.chars().count() > MAX_TEXT;
            if [&comment.text, &comment.author, excerpt]
                .into_iter()
                .any(too_long)
            {
                return Err(wrong(format!("Comment {number} is too long.")));
            }
            comments.push(comment);
        }
        Ok(Self {
            scope,
            comments,
            more: top,
        })
    }

    pub fn to_yaml(&self) -> String {
        let mut comments: Vec<_> = self.comments.iter().collect();
        comments.sort_by(|a, b| a.id.cmp(&b.id));
        let mut value = json!({
            "apiVersion": API_VERSION,
            "kind": KIND,
            "scope": self.scope,
            "comments": comments,
        });
        if let Value::Object(top) = &mut value {
            top.extend(self.more.clone());
        }
        to_yaml(&value)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Comment> {
        self.comments.iter_mut().find(|c| c.id == id)
    }
}

/// A ULID: later ones sort later, and no two are the same.
pub fn new_id() -> String {
    const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.unwrap_or_default();
    // Not secret, only different each time, on each computer.
    let mut hash = Sha256::new();
    for part in [
        u64::from(now.subsec_nanos()),
        u64::from(std::process::id()),
        COUNT.fetch_add(1, Relaxed),
        RandomState::new().hash_one(0),
        RandomState::new().hash_one(1),
    ] {
        hash.update(part.to_le_bytes());
    }
    let mut bits = now.as_millis() << 80;
    for (i, byte) in hash.finalize().iter().take(10).enumerate() {
        bits |= u128::from(*byte) << (8 * i);
    }
    (0..26)
        .rev()
        .map(|i| LETTERS[(bits >> (5 * i)) as usize & 31] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "apiVersion: foliolight/comments/v1
kind: CommentStore
scope:
  csp: Aster Example Cloud
  documentType: SSP
  region: kept
comments:
  - id: 01JBQ6Z7X4M9T2K8V3N5R0PWDA
    anchor:
      kind: oscal-control-id
      value: ac-2
      source: /system-security-plan
      key: control-id
      later: kept
    author: J. Reviewer
    created: \"2026-08-03T14:22:05Z\"
    updated: \"2026-08-03T14:22:05Z\"
    status: open
    severity: moderate
    text: |
      Clarify this.

      # Not a comment: 'really'
    priority: 3
future:
  a: 1
";

    #[test]
    fn what_is_not_known_is_kept() {
        let store = Store::read(FILE.as_bytes()).unwrap();
        assert_eq!(store.comments[0].severity, Some(Severity::Moderate));
        let written = store.to_yaml();
        for kept in ["region: kept", "later: kept", "priority: 3", "future:"] {
            assert!(written.contains(kept), "{written}");
        }
        assert_eq!(Store::read(written.as_bytes()).unwrap(), store);
        // Written the same way each time.
        assert_eq!(Store::read(written.as_bytes()).unwrap().to_yaml(), written);
    }

    #[test]
    fn a_file_that_is_not_understood_is_refused_as_a_whole() {
        for (from, to) in [
            ("status: open", "status: maybe"),
            ("comments/v1", "comments/v2"),
            ("    text: |", "    words: |"),
            ("    author: J. Reviewer", "    author: &a J. Reviewer"),
            ("  - id: 01JBQ6Z7X4M9T2K8V3N5R0PWDA", "  - id: ''"),
        ] {
            let text = FILE.replace(from, to);
            assert_ne!(text, FILE);
            assert!(Store::read(text.as_bytes()).is_err(), "{to}");
        }
        assert!(Store::read(b"").is_err());
        assert!(Store::read(b"\xff\xfe\x00").is_err());
    }

    #[test]
    fn ids_sort_by_time_and_differ() {
        let first = new_id();
        std::thread::sleep(std::time::Duration::from_millis(3));
        let second = new_id();
        assert!(first.len() == 26 && first < second);
        let many: HashSet<_> = (0..1000).map(|_| new_id()).collect();
        assert_eq!(many.len(), 1000);
    }

    #[test]
    fn only_the_last_files_are_remembered() {
        let mut comment = Store::read(FILE.as_bytes()).unwrap().comments.remove(0);
        for i in 0..30 {
            for _ in 0..2 {
                comment.saw(Seen {
                    file: format!("{i}.json"),
                    sha256: String::new(),
                    state: "attached".into(),
                    at: String::new(),
                    more: Map::new(),
                });
            }
        }
        assert_eq!(comment.seen_in.len(), 20);
        assert_eq!(comment.seen_in[19].file, "29.json");
    }
}
