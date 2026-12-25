// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Every file in the hostile corpus either opens as inert text or is refused
//! for the stated reason. Packs, comment files and exports have
//! their own tests beside the code that reads them.

#![allow(clippy::unwrap_used)]

use foliolight_core::archive::{Archive, ArchiveError};
use foliolight_core::document::{Document, Notice};
use foliolight_core::parsers::node::Flow;
use foliolight_core::paths::segments;
use foliolight_core::{Limits, Reason};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

/// Open a file, read all of it, and list its first level.
fn read(path: &Path) -> Result<Vec<Notice>, Reason> {
    let go = &mut |_| Flow::Continue;
    let document = Document::open(path, &Limits::default(), go)
        .map_err(|e| e.reason)?
        .unwrap();
    document.build_index(go).map_err(|e| e.reason)?;
    let root = document.root().map_err(|e| e.reason)?;
    document
        .children(root.at, 0, 100, Duration::from_secs(5))
        .and_then(foliolight_core::document::Nodes::undamaged)
        .map_err(|e| e.reason)?;
    Ok(document.notices().cloned().collect())
}

#[test]
fn the_corpus_is_refused_or_read_as_stated() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/malicious");
    let text = std::fs::read(folder.join("expected.json")).unwrap();
    let expected: serde_json::Value = serde_json::from_slice(&text).unwrap();
    let mut checked = 0;
    for case in expected["staticCases"].as_array().unwrap() {
        let file = case["file"].as_str().unwrap();
        let code = case["expectedCode"].as_str().unwrap();
        let category = case["category"].as_str().unwrap();
        if !["xml", "json", "yaml", "csv", "encoding", "markdown", "svg"].contains(&category) {
            continue;
        }
        checked += 1;
        let result = read(&folder.join(file));
        let good = match code {
            "xml_dtd_not_supported" => result == Err(Reason::Dtd),
            "depth_limit_exceeded" => result == Err(Reason::TooDeep),
            "yaml_aliases_not_supported" => result == Err(Reason::Alias),
            "duplicate_keys_warning" => result
                .as_ref()
                .is_ok_and(|n| n.iter().any(|n| matches!(n, Notice::DuplicateKey { .. }))),
            "invalid_utf8_replacement" => result
                .as_ref()
                .is_ok_and(|n| n.contains(&Notice::InvalidText)),
            "csv_malformed_or_nul" => match &result {
                Ok(notices) => !notices.is_empty(),
                Err(_) => true,
            },
            _ => result.is_ok(),
        };
        assert!(good, "{file}: expected {code}, got {result:?}");
    }
    assert!(checked >= 14, "only {checked} files were checked");
}

/// The pass that says a file was read to its end must see what a page would.
#[test]
fn an_entity_in_an_attribute_is_refused_while_reading() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xml");
    let go = &mut |_| Flow::Continue;
    std::fs::write(&path, "<a><b/><c d=\"&other;\"/></a>").unwrap();
    let document = Document::open(&path, &Limits::default(), go)
        .unwrap()
        .unwrap();
    assert_eq!(document.build_index(go).unwrap_err().reason, Reason::Entity);
    std::fs::write(&path, "<a><b/><c d=\"&amp;&#65;\"/></a>").unwrap();
    assert!(read(&path).is_ok());
}

#[test]
fn hostile_archives_give_nothing_unsafe() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/malicious");
    let archive = Archive::open(&folder.join("archive-path-traversal.zip")).unwrap();
    assert!(archive.left_out > 0);
    let mut look = vec![String::new()];
    while let Some(at) = look.pop() {
        for item in archive.list(&at) {
            assert!(segments(&item.path).is_ok(), "{}", item.path);
            if item.is_folder {
                look.push(item.path);
            }
        }
    }
    // An archive inside is a file like any other, and nothing opens it.
    let mut nested = Archive::open(&folder.join("archive-nested.zip")).unwrap();
    let inner = nested.list("");
    assert!(inner.iter().all(|i| !i.is_folder));
    assert!(nested.read(&inner[0].path, &Limits::default()).is_ok());
    let deeper = format!("{}/a.json", inner[0].path);
    let refused = nested.read(&deeper, &Limits::default());
    assert_eq!(refused.unwrap_err(), ArchiveError::Missing);
}

/// Files too large to keep in the repository.
#[test]
fn very_large_hostile_files_are_refused_quickly() {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, parts: &[&[u8]]| {
        let path = folder.path().join(name);
        let mut file = std::fs::File::create(&path).unwrap();
        for part in parts {
            file.write_all(part).unwrap();
        }
        path
    };
    let json = write("deep.json", &[&b"[".repeat(100_000)]);
    let xml = write("deep.xml", &[&b"<a>".repeat(100_000)]);
    let string = write(
        "string.json",
        &[b"{\"a\":\"", &vec![b'x'; 70 * 1024 * 1024], b"\"}"],
    );
    let columns = write("columns.csv", &[&b"a,".repeat(100_000), b"a\n1,2\n"]);
    let cell = write(
        "cell.csv",
        &[b"a,b\n1,", &vec![b'x'; 50 * 1024 * 1024], b"\n"],
    );
    let huge = write("huge.json", &[b"{}"]);
    std::fs::File::options()
        .write(true)
        .open(&huge)
        .unwrap()
        .set_len(600 * 1024 * 1024)
        .unwrap();
    for (path, reason) in [
        (json, Reason::TooDeep),
        (xml, Reason::TooDeep),
        (string, Reason::StringTooLong),
        (columns, Reason::TooLarge),
        (cell, Reason::StringTooLong),
        (huge, Reason::TooLarge),
    ] {
        let started = Instant::now();
        assert_eq!(read(&path), Err(reason), "{}", path.display());
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{}",
            path.display()
        );
    }
}
