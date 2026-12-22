// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Opens package files read-only, including gzip-compressed JSON.

use crate::Limits;
use flate2::read::MultiGzDecoder;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

/// Real JSON rarely compresses beyond about 100 to 1. A file far past that is
/// treated as a decompression bomb once it has produced this much.
const MAX_RATIO: u64 = 200;
const RATIO_FLOOR: u64 = 16 * 1024 * 1024;

/// Open for reading only. On Windows the standard library already shares the
/// file for reading, writing and deleting, so sync tools are never blocked.
pub fn open_document(path: &Path, limits: &Limits) -> io::Result<Box<dyn Read + Send>> {
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    let gzip = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    if !gzip {
        return Ok(Box::new(file));
    }
    Ok(Box::new(Capped {
        inner: MultiGzDecoder::new(BufReader::new(file)),
        produced: 0,
        limit: limits
            .max_file_bytes
            .min(RATIO_FLOOR.max(size.saturating_mul(MAX_RATIO))),
    }))
}

/// Stops with an error once more than `limit` bytes have come out.
struct Capped<R> {
    inner: R,
    produced: u64,
    limit: u64,
}

impl<R: Read> Read for Capped<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(out)?;
        self.produced += n as u64;
        if self.produced > self.limit {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "the compressed file expands beyond the limit",
            ));
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    fn read(name: &str, content: &[u8], limits: &Limits) -> io::Result<Vec<u8>> {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(name);
        let mut encoder = GzEncoder::new(File::create(&path).unwrap(), Compression::best());
        encoder.write_all(content).unwrap();
        encoder.finish().unwrap();
        let mut out = Vec::new();
        open_document(&path, limits)?.read_to_end(&mut out)?;
        Ok(out)
    }

    #[test]
    fn compressed_json_reads_like_the_original() {
        let content = br#"{"a":[1,2,3]}"#;
        let limits = Limits::default();
        assert_eq!(read("x.json.gz", content, &limits).unwrap(), content);
        assert_eq!(read("x.JSON.GZ", content, &limits).unwrap(), content);
    }

    #[test]
    fn suspicious_expansion_is_stopped() {
        let bomb = vec![b' '; 40 * 1024 * 1024];
        let error = read("x.json.gz", &bomb, &Limits::default()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    }

    #[test]
    fn the_normal_file_limit_applies_after_decompression() {
        let limits = Limits {
            max_file_bytes: 1000,
            ..Limits::default()
        };
        let error = read("x.json.gz", &[b' '; 1001], &limits).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    }
}
