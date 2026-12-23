// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Comparing a file with a hash the user pasted, or a list in its folder.

use crate::failure::Answer;
use foliolight_core::paths::segments;
use serde_json::{Value, json};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const LISTS: &[&str] = &["sha256sums", "sha256sums.txt", "checksums.txt"];
const MAX_LIST: u64 = 4 * 1024 * 1024;
const PREFIXES: &[&str] = &[
    "sha256:", "sha-256:", "sha384:", "sha-384:", "sha512:", "sha-512:",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pasted {
    Hash {
        bits: usize,
        hex: String,
    },
    /// MD5 or SHA-1, which are too weak for this check.
    Weak(&'static str),
    NotAHash,
}

/// Read what the user pasted: a bare hash, one with spaces, one with a
/// `sha256:` prefix, or a whole line of a hash list.
pub fn read(text: &str) -> Pasted {
    let lower = text.trim().to_lowercase();
    let body = PREFIXES
        .iter()
        .find_map(|p| lower.strip_prefix(p))
        .unwrap_or(&lower);
    let whole: String = body.split_whitespace().collect();
    let first = body.split_whitespace().next().unwrap_or("");
    for hex in [whole.as_str(), first] {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        match hex.len() {
            64 | 96 | 128 => {
                return Pasted::Hash {
                    bits: hex.len() * 4,
                    hex: hex.to_owned(),
                };
            }
            32 => return Pasted::Weak("MD5"),
            40 => return Pasted::Weak("SHA-1"),
            _ => {}
        }
    }
    Pasted::NotAHash
}

fn digest<D: Digest>(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = D::new();
    let mut chunk = vec![0; 256 * 1024];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    let hash = hasher.finalize();
    Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
}

/// Hash a file with SHA-256, SHA-384 or SHA-512, by its size in bits.
pub fn hash(path: &Path, bits: usize) -> io::Result<String> {
    match bits {
        384 => digest::<Sha384>(path),
        512 => digest::<Sha512>(path),
        _ => digest::<Sha256>(path),
    }
}

/// File names and SHA-256 hashes from a list in `sha256sum` format.
pub fn read_list(path: &Path) -> io::Result<Vec<(String, String)>> {
    if std::fs::metadata(path)?.len() > MAX_LIST {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(entries(&std::fs::read(path)?))
}

/// The same from the content of the list.
pub fn entries(list: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(list);
    let text = text.trim_start_matches('\u{feff}');
    let names = text.lines().filter_map(list_line);
    names.map(|(h, n)| (n.to_owned(), h.to_owned())).collect()
}

pub fn compare(text: &str, path: &Path, sha256: Option<&str>) -> Answer<Value> {
    Ok(match read(text) {
        Pasted::NotAHash => json!({"result": "not-a-hash"}),
        Pasted::Weak(name) => json!({"result": "weak", "algorithm": name}),
        Pasted::Hash { bits, hex } => {
            let actual = match bits {
                256 => match sha256 {
                    Some(known) => known.to_owned(),
                    None => return Ok(json!({"result": "waiting"})),
                },
                bits => hash(path, bits)?,
            };
            let result = if actual == hex { "match" } else { "different" };
            json!({"result": result, "algorithm": format!("SHA-{bits}")})
        }
    })
}

/// Look for a hash list beside the file that names it.
pub fn folder_list(path: &Path, sha256: &str) -> io::Result<Option<Value>> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(None);
    };
    let name = name.to_string_lossy();
    for entry in std::fs::read_dir(folder)?.take(5000) {
        let entry = entry?;
        let list = entry.file_name().to_string_lossy().into_owned();
        let lower = list.to_lowercase();
        let known = LISTS.contains(&lower.as_str()) || lower.ends_with(".sha256");
        // Links are not followed, and a huge "list" is not one.
        let usable = |m: std::fs::Metadata| m.is_file() && m.len() <= MAX_LIST;
        if !known || !entry.metadata().is_ok_and(usable) {
            continue;
        }
        let text = String::from_utf8_lossy(&std::fs::read(entry.path())?).into_owned();
        if let Some(listed) = listed_hash(&text, &name) {
            let same = listed.eq_ignore_ascii_case(sha256);
            return Ok(Some(json!({
                "list": list,
                "result": if same { "match" } else { "different" },
            })));
        }
    }
    Ok(None)
}

/// The hash and file name on one line of a list.
fn list_line(line: &str) -> Option<(&str, &str)> {
    let (hash, rest) = line.trim().split_once(char::is_whitespace)?;
    let file = rest.trim_start().trim_start_matches('*');
    let file = file.strip_prefix("./").unwrap_or(file);
    let good = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
    good.then_some((hash, file))
}

fn listed_hash<'t>(text: &'t str, name: &str) -> Option<&'t str> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(list_line)
        .find(|(_, file)| segments(file).is_ok_and(|s| s == [name]))
        .map(|(hash, _)| hash)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn pasted_text() {
        let hash = Pasted::Hash {
            bits: 256,
            hex: ABC.into(),
        };
        for text in [
            ABC.to_owned(),
            ABC.to_uppercase(),
            format!("sha256:{ABC}"),
            format!("  {} {}\n{}", &ABC[..8], &ABC[8..30], &ABC[30..]),
            format!("{ABC}  ssp-2026-10.json"),
            format!("{ABC} *a b.json"),
        ] {
            assert_eq!(read(&text), hash, "{text}");
        }
        assert_eq!(read(&"a".repeat(32)), Pasted::Weak("MD5"));
        assert_eq!(read(&"a".repeat(40)), Pasted::Weak("SHA-1"));
        for text in ["", "hello", "ab", &"g".repeat(64)] {
            assert_eq!(read(text), Pasted::NotAHash, "{text}");
        }
    }

    #[test]
    fn files_and_lists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a b.json");
        std::fs::write(&path, "abc").unwrap();
        let result = |text: &str| compare(text, &path, Some(ABC)).unwrap()["result"].clone();
        assert_eq!(result(ABC), "match");
        assert_eq!(result(&ABC.replace('b', "c")), "different");
        let long = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
                    2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";
        assert_eq!(result(long), "match");
        assert_eq!(folder_list(&path, ABC).unwrap(), None);
        std::fs::write(
            dir.path().join("SHA256SUMS"),
            format!("{}  other.json\n{ABC} *./a b.json\n", "0".repeat(64)),
        )
        .unwrap();
        let found = folder_list(&path, ABC).unwrap().unwrap();
        assert_eq!(found, json!({"list": "SHA256SUMS", "result": "match"}));
    }
}
