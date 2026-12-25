// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Read-only access to a document's bytes from any position, by any number of
//! threads at once.

use crate::Limits;
use crate::dates::Millis;
use crate::library::modified;
use crate::open::open_document;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone)]
enum Bytes {
    File(Arc<File>),
    Memory(Arc<[u8]>),
}

/// What identifies the version of a file that was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    pub modified: Option<Millis>,
}

#[derive(Debug, Clone)]
pub struct Source {
    bytes: Bytes,
    len: u64,
}

/// The stamp of the file now on disk, to notice changes.
pub fn stamp(path: &Path) -> io::Result<Stamp> {
    let meta = std::fs::metadata(path)?;
    Ok(Stamp {
        size: meta.len(),
        modified: modified(&meta),
    })
}

impl Source {
    /// Compressed files are expanded in memory, never on disk.
    pub fn open(path: &Path, limits: &Limits) -> io::Result<Self> {
        let too_large = || io::Error::from(io::ErrorKind::FileTooLarge);
        let file = File::open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if meta.len() > limits.max_file_bytes {
            return Err(too_large());
        }
        let gzip = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
        if gzip {
            let mut bytes = Vec::new();
            open_document(path, limits)?.read_to_end(&mut bytes)?;
            return Ok(Self::from_bytes(bytes));
        }
        Ok(Self {
            len: meta.len(),
            bytes: Bytes::File(Arc::new(file)),
        })
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self {
            len: bytes.len() as u64,
            bytes: Bytes::Memory(bytes.into()),
        }
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn reader(&self) -> SourceReader {
        SourceReader {
            source: self.clone(),
            position: 0,
        }
    }

    /// Bytes from `start`, up to `max` or the end of the file.
    pub fn slice(&self, start: u64, max: u64) -> io::Result<Vec<u8>> {
        let mut reader = self.reader();
        reader.position = start;
        let mut out = Vec::new();
        reader.take(max).read_to_end(&mut out)?;
        Ok(out)
    }

    /// SHA-256 of the content, in hex. `None` when cancelled. For compressed
    /// files this is the hash of what is inside.
    pub fn sha256(&self, cancelled: &dyn Fn() -> bool) -> io::Result<Option<String>> {
        hash(self.reader(), cancelled)
    }
}

/// SHA-256 of a file exactly as it is on disk.
pub fn hash_file(path: &Path, cancelled: &dyn Fn() -> bool) -> io::Result<Option<String>> {
    hash(File::open(path)?, cancelled)
}

fn hash<R: Read>(mut reader: R, cancelled: &dyn Fn() -> bool) -> io::Result<Option<String>> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        if cancelled() {
            return Ok(None);
        }
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    let digest = hasher.finalize();
    Ok(Some(digest.iter().map(|b| format!("{b:02x}")).collect()))
}

#[derive(Debug, Clone)]
pub struct SourceReader {
    source: Source,
    position: u64,
}

impl Read for SourceReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = match &self.source.bytes {
            Bytes::File(file) => read_at(file, out, self.position)?,
            Bytes::Memory(bytes) => {
                let from = usize::try_from(self.position)
                    .unwrap_or(usize::MAX)
                    .min(bytes.len());
                (&bytes[from..]).read(out)?
            }
        };
        self.position += n as u64;
        Ok(n)
    }
}

impl Seek for SourceReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.source.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
        };
        self.position = target.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

#[cfg(unix)]
fn read_at(file: &File, out: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, out, at)
}

#[cfg(windows)]
fn read_at(file: &File, out: &mut [u8], at: u64) -> io::Result<usize> {
    match std::os::windows::fs::FileExt::seek_read(file, out, at) {
        // Windows reports reading at the very end as an error.
        Err(e) if e.raw_os_error() == Some(38) => Ok(0),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readers_do_not_disturb_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        std::fs::write(&path, b"0123456789").unwrap();
        let source = Source::open(&path, &Limits::default()).unwrap();
        let mut one = source.reader();
        one.seek(SeekFrom::Start(5)).unwrap();
        assert_eq!(source.slice(2, 3).unwrap(), b"234");
        let mut rest = String::new();
        one.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "56789");
        assert_eq!(source.slice(50, 3).unwrap(), b"");
    }

    #[test]
    fn known_hash() {
        let source = Source::from_bytes(b"abc".to_vec());
        assert_eq!(
            source.sha256(&|| false).unwrap().unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(source.sha256(&|| true).unwrap(), None);
    }

    #[test]
    fn folders_and_large_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Source::open(dir.path(), &Limits::default()).is_err());
        let path = dir.path().join("a.json");
        std::fs::write(&path, b"0123456789").unwrap();
        let limits = Limits {
            max_file_bytes: 9,
            ..Limits::default()
        };
        let error = Source::open(&path, &limits).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    }
}
