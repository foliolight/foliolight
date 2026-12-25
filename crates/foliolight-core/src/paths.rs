// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Paths inside a library. The UI only ever sends paths relative to a library
//! root, and they are checked here before anything touches the disk.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    /// Not a plain relative path, or a name Windows treats specially.
    NotAllowed,
    /// The path goes through a link and links are not followed.
    Link,
    /// A link leads outside the library.
    Outside,
    Missing,
}

/// Names Windows gives to devices, with or without an extension.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    ["COM", "LPT"].iter().any(|port| {
        upper.strip_prefix(port).is_some_and(|n| {
            let mut chars = n.chars();
            matches!(chars.next(), Some('1'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
        })
    })
}

/// Split a `/`-separated relative path into names, refusing anything that
/// could mean something other than a plain file or folder. The Windows rules
/// apply everywhere, so a library behaves the same on every machine.
pub fn segments(relative: &str) -> Result<Vec<&str>, PathError> {
    if relative.is_empty() {
        return Ok(Vec::new());
    }
    relative
        .split('/')
        .map(|name| {
            let bad = name.is_empty()
                || name == "."
                || name == ".."
                || name.ends_with(['.', ' '])
                || name.chars().any(|c| {
                    c < ' ' || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                })
                || is_device(name);
            if bad {
                Err(PathError::NotAllowed)
            } else {
                Ok(name)
            }
        })
        .collect()
}

/// Turn a relative path into a real one that is certain to be in the library.
pub fn resolve(root: &Path, relative: &str, follow_links: bool) -> Result<PathBuf, PathError> {
    let mut path = root.to_path_buf();
    for name in segments(relative)? {
        path.push(name);
        let meta = path.symlink_metadata().map_err(|_| PathError::Missing)?;
        // On Windows this is also true for junctions.
        if meta.file_type().is_symlink() && !follow_links {
            return Err(PathError::Link);
        }
    }
    let real_root = root.canonicalize().map_err(|_| PathError::Missing)?;
    let real = path.canonicalize().map_err(|_| PathError::Missing)?;
    if real.starts_with(&real_root) {
        Ok(path)
    } else {
        Err(PathError::Outside)
    }
}

/// The whole of a small file. The limit holds even when the file grows while
/// it is read, and only a real file is read, never a device or a pipe.
pub fn read_small(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    if !path.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path)?;
    file.take(most.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_names_are_refused() {
        for bad in [
            "../x",
            "a/../../x",
            "/etc/passwd",
            "a//b",
            "C:/x",
            "a\\b",
            "x.json:stream",
            "NUL",
            "con.json",
            "a/COM1",
            "LPT9.txt",
            "dir./x",
            "dir /x",
            ".",
            "a\0b",
            "\\\\server\\s",
        ] {
            assert_eq!(segments(bad), Err(PathError::NotAllowed), "{bad:?}");
        }
        for good in [
            "a",
            "a/b c/d.json",
            "console.json",
            "COM10",
            "Zażółć/ß.xml",
            ".hidden",
        ] {
            assert!(segments(good).is_ok(), "{good:?}");
        }
    }

    #[test]
    fn real_files_resolve_and_missing_ones_do_not() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.json"), "{}").unwrap();
        assert!(resolve(dir.path(), "a.json", false).is_ok());
        assert!(resolve(dir.path(), "", false).is_ok());
        assert_eq!(
            resolve(dir.path(), "b.json", false),
            Err(PathError::Missing)
        );
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_only_when_allowed_and_inside() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("real")).unwrap();
        std::fs::write(dir.path().join("real/a"), "").unwrap();
        std::fs::write(other.path().join("a"), "").unwrap();
        symlink(dir.path().join("real"), dir.path().join("in")).unwrap();
        symlink(other.path(), dir.path().join("out")).unwrap();
        assert_eq!(resolve(dir.path(), "in/a", false), Err(PathError::Link));
        assert!(resolve(dir.path(), "in/a", true).is_ok());
        assert_eq!(resolve(dir.path(), "out/a", false), Err(PathError::Link));
        assert_eq!(resolve(dir.path(), "out/a", true), Err(PathError::Outside));
    }
}
