// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Puts the packs in `packs/bundled` inside the program, as plain bytes. They
//! go through the same reader as any other pack.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn files(folder: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            files(&entry.path(), out)?;
        } else if matches!(
            entry.path().extension().and_then(|e| e.to_str()),
            Some("yaml" | "json" | "xsd")
        ) {
            out.push(entry.path());
        }
    }
    out.sort();
    Ok(())
}

fn main() -> io::Result<()> {
    let own = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let bundled = own.join("../../packs/bundled").canonicalize()?;
    println!("cargo::rerun-if-changed={}", bundled.display());
    let mut packs: Vec<PathBuf> = fs::read_dir(&bundled)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<_>>()?;
    packs.retain(|p| p.is_dir());
    packs.sort();
    let mut text = String::from("&[\n");
    for pack in packs {
        text.push_str("    &[\n");
        let mut found = Vec::new();
        files(&pack, &mut found)?;
        for file in found {
            let name = file.strip_prefix(&pack).map_err(io::Error::other)?;
            let name = name.to_string_lossy().replace('\\', "/");
            let path = file.to_string_lossy();
            let _ = writeln!(text, "        ({name:?}, include_bytes!({path:?})),");
        }
        text.push_str("    ],\n");
    }
    text.push_str("]\n");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    fs::write(out.join("packs.rs"), text)
}
