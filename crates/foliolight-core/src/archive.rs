// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Read-only access to the files inside a zip archive. One file at a time is
//! expanded, in memory. Nothing is ever extracted to disk.

use crate::Limits;
use crate::open::Capped;
use crate::paths::segments;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use zip::ZipArchive;
use zip::result::ZipError;

/// Most files in one archive.
pub const MAX_ENTRIES: u64 = 10_000;
/// Most bytes read to learn what an archive holds.
const MAX_DIRECTORY: u64 = 32 * 1024 * 1024;
/// The end record, with the longest comment that can follow it.
const MAX_TAIL: u64 = 22 + 65_535;
const END: &[u8] = b"PK\x05\x06";
const END_64_LOCATOR: &[u8] = b"PK\x06\x07";
const END_64: &[u8] = b"PK\x06\x06";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveError {
    /// Not a zip archive, or a damaged one.
    Damaged,
    TooManyFiles,
    /// The file expands beyond the size limit, or suspiciously far.
    TooLarge,
    /// Protected with a password.
    Locked,
    /// Packed in a way that is not supported.
    Method,
    Missing,
    Denied,
    Unreadable,
}

impl From<io::Error> for ArchiveError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::FileTooLarge => Self::TooLarge,
            io::ErrorKind::NotFound => Self::Missing,
            io::ErrorKind::PermissionDenied => Self::Denied,
            io::ErrorKind::InvalidData
            | io::ErrorKind::InvalidInput
            | io::ErrorKind::UnexpectedEof => Self::Damaged,
            // The directory did not fit in what may be read of it.
            io::ErrorKind::QuotaExceeded => Self::TooManyFiles,
            _ => Self::Unreadable,
        }
    }
}

impl From<ZipError> for ArchiveError {
    fn from(error: ZipError) -> Self {
        match error {
            ZipError::Io(error) => error.into(),
            ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED)
            | ZipError::InvalidPassword => Self::Locked,
            ZipError::UnsupportedArchive(_) | ZipError::CompressionMethodNotSupported(_) => {
                Self::Method
            }
            ZipError::FileNotFound => Self::Missing,
            _ => Self::Damaged,
        }
    }
}

/// Stops once `left` bytes have been read, so that an archive cannot make its
/// list of files cost more than it should.
struct Metered<R> {
    inner: R,
    left: Arc<AtomicU64>,
}

impl<R: Read> Read for Metered<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let left = self.left.load(Relaxed);
        if left == 0 && !out.is_empty() {
            return Err(io::ErrorKind::QuotaExceeded.into());
        }
        let most = usize::try_from(left).unwrap_or(usize::MAX).min(out.len());
        let n = self.inner.read(&mut out[..most])?;
        self.left.store(left - n as u64, Relaxed);
        Ok(n)
    }
}

impl<R: Seek> Seek for Metered<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    /// Path inside the archive.
    pub path: String,
    pub is_folder: bool,
    pub size: u64,
}

struct Inside {
    index: usize,
    size: u64,
}

pub struct Archive<R: Read + Seek> {
    zip: ZipArchive<BufReader<Metered<R>>>,
    files: BTreeMap<String, Inside>,
    /// Files left out: names that are not safe, links, and second files with
    /// a name that was already there.
    pub left_out: u64,
}

fn number(bytes: &[u8], at: usize, size: usize) -> Option<u64> {
    let part = bytes.get(at..at + size)?;
    Some(part.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b)))
}

/// How many files an archive says it has. There can be more than one end
/// record, and readers differ in which they believe, so the largest counts.
fn stated_count<R: Read + Seek>(reader: &mut R) -> Result<u64, ArchiveError> {
    let length = reader.seek(SeekFrom::End(0))?;
    let start = length.saturating_sub(MAX_TAIL + 20);
    reader.seek(SeekFrom::Start(start))?;
    let mut tail = Vec::new();
    reader.take(MAX_TAIL + 20).read_to_end(&mut tail)?;
    let mut most = None;
    for at in 0..tail.len() {
        let rest = &tail[at..];
        let count = if rest.starts_with(END) {
            match number(rest, 10, 2) {
                // The number is in a larger record, which has its own locator.
                Some(0xFFFF) => Some(0),
                count => count,
            }
        } else if rest.starts_with(END_64_LOCATOR) {
            let Some(place) = number(rest, 8, 8) else {
                continue;
            };
            let mut record = Vec::new();
            reader.seek(SeekFrom::Start(place))?;
            reader.take(56).read_to_end(&mut record)?;
            if !record.starts_with(END_64) {
                return Err(ArchiveError::Damaged);
            }
            number(&record, 32, 8)
        } else {
            None
        };
        most = most.max(count);
    }
    most.ok_or(ArchiveError::Damaged)
}

impl Archive<File> {
    pub fn open(path: &Path) -> Result<Self, ArchiveError> {
        Self::read_from(File::open(path)?)
    }
}

impl<R: Read + Seek> Archive<R> {
    pub fn read_from(mut reader: R) -> Result<Self, ArchiveError> {
        let stated = stated_count(&mut reader)?;
        if stated > MAX_ENTRIES {
            return Err(ArchiveError::TooManyFiles);
        }
        let left = Arc::new(AtomicU64::new(MAX_DIRECTORY));
        let metered = Metered {
            inner: reader,
            left: Arc::clone(&left),
        };
        let zip = ZipArchive::new(BufReader::new(metered))?;
        if zip.len() as u64 > MAX_ENTRIES {
            return Err(ArchiveError::TooManyFiles);
        }
        // The same raw name twice is already gone from this list.
        let mut left_out = stated.saturating_sub(zip.len() as u64);
        let mut files = BTreeMap::new();
        for index in 0..zip.len() {
            let file = zip.by_index_data(index)?;
            if file.is_dir() {
                continue;
            }
            // Some tools on Windows write the wrong slash.
            let name = file.name()?.replace('\\', "/");
            if name.starts_with("__MACOSX/") {
                continue;
            }
            let size = file.size();
            if segments(&name).is_err() || file.is_symlink() || files.contains_key(&name) {
                left_out += 1;
                continue;
            }
            files.insert(name, Inside { index, size });
        }
        left.store(u64::MAX, Relaxed);
        Ok(Self {
            zip,
            files,
            left_out,
        })
    }

    /// The files and folders in one folder. `folder` is empty for the top.
    pub fn list(&self, folder: &str) -> Vec<Item> {
        let start = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let mut found: Vec<Item> = Vec::new();
        for (path, file) in self.files.range(start.clone()..) {
            let Some(rest) = path.strip_prefix(&start) else {
                break;
            };
            let (name, is_folder) = match rest.split_once('/') {
                Some((name, _)) => (name, true),
                None => (rest, false),
            };
            // Files of one folder are next to each other, but for names that
            // sort between "a" and "a/", so look further back than the last.
            if is_folder && found.iter().rev().any(|i| i.is_folder && i.name == name) {
                continue;
            }
            found.push(Item {
                name: name.to_owned(),
                path: format!("{start}{name}"),
                is_folder,
                size: if is_folder { 0 } else { file.size },
            });
        }
        found
    }

    /// The size that the archive states. The content can still be larger.
    pub fn size_of(&self, path: &str) -> Option<u64> {
        self.files.get(path).map(|f| f.size)
    }

    /// Expand one file in memory.
    pub fn read(&mut self, path: &str, limits: &Limits) -> Result<Vec<u8>, ArchiveError> {
        let mut bytes = Vec::new();
        self.stream(path, limits)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Expand one file while it is read, within the limits.
    pub(crate) fn stream(
        &mut self,
        path: &str,
        limits: &Limits,
    ) -> Result<impl Read, ArchiveError> {
        let index = self.files.get(path).ok_or(ArchiveError::Missing)?.index;
        let file = self.zip.by_index(index)?;
        if file.size() > limits.max_file_bytes {
            return Err(ArchiveError::TooLarge);
        }
        let packed = file.compressed_size();
        Ok(Capped::new(file, packed, limits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            if name.ends_with('/') {
                zip.add_directory(*name, SimpleFileOptions::default())
                    .unwrap();
            } else {
                zip.start_file(*name, SimpleFileOptions::default()).unwrap();
                zip.write_all(content).unwrap();
            }
        }
        zip.finish().unwrap().into_inner()
    }

    fn open(bytes: Vec<u8>) -> Result<Archive<Cursor<Vec<u8>>>, ArchiveError> {
        Archive::read_from(Cursor::new(bytes))
    }

    fn names(archive: &Archive<Cursor<Vec<u8>>>, folder: &str) -> Vec<String> {
        let items = archive.list(folder).into_iter();
        items
            .map(|i| if i.is_folder { i.name + "/" } else { i.name })
            .collect()
    }

    #[test]
    fn folders_are_listed_one_at_a_time() {
        let mut archive = open(pack(&[
            ("SSP/", b""),
            ("SSP/a.json", b"{}"),
            ("SSP/old/b.json", b"[1]"),
            ("SSP/old/c.json", b""),
            ("SSP.txt", b"x"),
            ("SSPs/d.json", b""),
            ("empty/", b""),
            ("top.json", b"1"),
            ("__MACOSX/._top.json", b""),
        ]))
        .unwrap();
        assert_eq!(
            names(&archive, ""),
            ["SSP.txt", "SSP/", "SSPs/", "top.json"]
        );
        assert_eq!(names(&archive, "SSP"), ["a.json", "old/"]);
        assert_eq!(names(&archive, "SSP/old"), ["b.json", "c.json"]);
        assert_eq!(names(&archive, "nowhere"), [""; 0]);
        assert_eq!(archive.left_out, 0);
        let limits = Limits::default();
        assert_eq!(archive.read("SSP/old/b.json", &limits).unwrap(), b"[1]");
        for gone in ["SSP", "SSP/", "b.json", ""] {
            assert_eq!(archive.read(gone, &limits), Err(ArchiveError::Missing));
        }
    }

    #[test]
    fn unsafe_names_are_left_out() {
        let bad = [
            "../up.json",
            "/etc/passwd",
            "a/../../b.json",
            "C:/x.json",
            "\\\\server\\share\\x.json",
            "NUL.json",
            "a/com1.json",
            "x.json:stream",
            "dot./x.json",
        ];
        let mut files: Vec<(&str, &[u8])> = bad.iter().map(|n| (*n, &b"1"[..])).collect();
        files.push(("folder\\good.json", b"2"));
        let mut archive = open(pack(&files)).unwrap();
        assert_eq!(archive.left_out, bad.len() as u64);
        assert_eq!(names(&archive, ""), ["folder/"]);
        let limits = Limits::default();
        assert_eq!(archive.read("folder/good.json", &limits).unwrap(), b"2");
        for name in bad {
            assert_eq!(archive.read(name, &limits), Err(ArchiveError::Missing));
        }
    }

    #[test]
    fn a_name_used_twice_is_counted() {
        // Another reader could show the other file under this name.
        let mut bytes = pack(&[("a.json", b"1"), ("b.json", b"2")]);
        while let Some(at) = bytes.windows(6).position(|w| w == b"b.json") {
            bytes[at] = b'a';
        }
        assert_eq!(open(bytes).unwrap().left_out, 1);
        assert_eq!(
            open(pack(&[("a/b", b""), ("a\\b", b"")])).unwrap().left_out,
            1
        );
    }

    #[test]
    fn bombs_are_stopped() {
        let limits = Limits::default();
        let zeros = vec![0; 40 * 1024 * 1024];
        let bytes = pack(&[("zeros.json", &zeros)]);
        let mut archive = open(bytes.clone()).unwrap();
        assert_eq!(
            archive.read("zeros.json", &limits),
            Err(ArchiveError::TooLarge)
        );
        // A false size does not help.
        let mut lying = bytes;
        let real = (40 * 1024 * 1024_u32).to_le_bytes();
        while let Some(at) = lying.windows(4).position(|w| w == real) {
            lying[at..at + 4].copy_from_slice(&5_u32.to_le_bytes());
        }
        let mut archive = open(lying).unwrap();
        assert_eq!(archive.size_of("zeros.json"), Some(5));
        assert!(archive.read("zeros.json", &limits).is_err());

        let small = Limits {
            max_file_bytes: 3,
            ..Limits::default()
        };
        let mut archive = open(pack(&[("a", b"1234")])).unwrap();
        assert_eq!(archive.read("a", &small), Err(ArchiveError::TooLarge));
    }

    #[test]
    fn too_many_files_are_refused_before_they_are_read() {
        let names: Vec<String> = (0..=MAX_ENTRIES).map(|i| i.to_string()).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
        assert!(open(pack(&files[1..])).is_ok());
        assert_eq!(open(pack(&files)).err(), Some(ArchiveError::TooManyFiles));

        // A count that is only claimed must not cost memory either.
        let mut claims = pack(&[("a", b"1")]);
        let end = claims.len() - 22;
        claims[end + 10..end + 12].copy_from_slice(&60_000_u16.to_le_bytes());
        assert_eq!(open(claims).err(), Some(ArchiveError::TooManyFiles));
    }

    #[test]
    fn what_is_not_an_archive_or_is_damaged_says_so() {
        for bytes in [&b""[..], b"PK", b"{\"a\": 1}", b"PK\x05\x06"] {
            assert_eq!(open(bytes.to_vec()).err(), Some(ArchiveError::Damaged));
        }
        let whole = pack(&[("a.json", b"some text that is stored here")]);
        for length in 0..whole.len() {
            assert!(open(whole[..length].to_vec()).is_err());
        }
        // A changed byte in the content is noticed by its check sum.
        let mut changed = whole;
        changed[40] ^= 1;
        if let Ok(mut archive) = open(changed) {
            assert!(archive.read("a.json", &Limits::default()).is_err());
        }
    }
}
