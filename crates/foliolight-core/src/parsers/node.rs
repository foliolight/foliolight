// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Types shared by every parser, and the offset index behind paging.

use crate::{ReadError, Reason};
use std::collections::HashMap;
use std::io::{Seek, SeekFrom};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Object,
    Array,
    String,
    Number,
    Bool,
    Null,
    Element,
    Attribute,
    Text,
}

/// Whether the scan should go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Stopped,
}

/// Where a value starts. `depth` is 0 for the document root.
#[derive(Debug, Clone, Copy)]
pub struct Position {
    pub depth: usize,
    pub start: u64,
    pub line: u64,
    /// Start of the field name for object members, otherwise same as `start`.
    pub entry: u64,
    pub entry_line: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Child {
    pub name: Option<String>,
    pub kind: Kind,
    pub start: u64,
    /// `None` when the page was returned before the end was reached.
    pub end: Option<u64>,
    pub line: u64,
    /// Direct children, for a container whose end was reached.
    pub children: Option<u64>,
    /// XML attributes, in file order. Empty for other formats.
    pub attributes: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<Child>,
    /// True when the time budget ran out before the page was full.
    pub partial: bool,
    /// The damage that stopped the page, if any. The items before it are good,
    /// and the last may have been cut short.
    pub damage: Option<ReadError>,
}

/// Keep what came before the damage. A page with nothing in it, or a disk that
/// failed, is still an error.
pub(super) fn stopped_by_damage<T>(
    scan: Result<T, ReadError>,
    items: &[Child],
) -> Result<Option<ReadError>, ReadError> {
    match scan {
        Ok(_) => Ok(None),
        Err(error) if error.reason != Reason::Io && !items.is_empty() => Ok(Some(error)),
        Err(error) => Err(error),
    }
}

/// Which children to return.
#[derive(Debug, Clone, Copy)]
pub struct Request {
    /// Start offset and line of the container.
    pub container: u64,
    pub line: u64,
    pub first: u64,
    pub count: usize,
    pub budget: Duration,
}

/// A checkpoint is kept for every this many children.
pub(super) const STRIDE: u64 = 1000;
/// Containers deeper than this are found on demand.
const INDEX_DEPTH: usize = 4;
/// Containers with fewer children are not recorded, except the outermost.
const MIN_CHILDREN: u64 = 64;

#[derive(Debug, Clone, Default)]
pub(super) struct Container {
    pub children: u64,
    /// Offset and line of child 0, 1000, 2000 and so on.
    pub checkpoints: Vec<(u64, u64)>,
}

/// Offsets of large containers near the root. Holds no content.
#[derive(Debug, Default)]
pub struct OffsetIndex {
    containers: HashMap<u64, Container>,
}

impl OffsetIndex {
    pub(super) fn get(&self, offset: u64) -> Option<&Container> {
        self.containers.get(&offset)
    }

    /// Direct children of the container that starts at `offset`, if recorded.
    pub fn child_count(&self, offset: u64) -> Option<u64> {
        self.get(offset).map(|c| c.children)
    }

    /// Approximate memory used, for the budget in the parsers spec.
    pub fn bytes(&self) -> usize {
        self.containers
            .values()
            .map(|c| size_of::<(u64, Container)>() + c.checkpoints.capacity() * 16)
            .sum()
    }
}

pub(super) struct IndexBuilder<'a> {
    index: OffsetIndex,
    open: Vec<(u64, Container)>,
    progress: &'a mut dyn FnMut(u64) -> Flow,
}

impl<'a> IndexBuilder<'a> {
    pub fn new(progress: &'a mut dyn FnMut(u64) -> Flow) -> Self {
        Self {
            index: OffsetIndex::default(),
            open: Vec::new(),
            progress,
        }
    }

    pub fn child(&mut self, at: Position) {
        if at.depth == 0 || at.depth > INDEX_DEPTH + 1 {
            return;
        }
        if let Some((_, parent)) = self.open.get_mut(at.depth - 1) {
            if parent.children.is_multiple_of(STRIDE) {
                parent.checkpoints.push((at.entry, at.entry_line));
            }
            parent.children += 1;
        }
    }

    pub fn open(&mut self, at: Position) {
        if at.depth <= INDEX_DEPTH {
            self.open.push((at.start, Container::default()));
        }
    }

    pub fn close(&mut self, depth: usize) {
        if depth <= INDEX_DEPTH
            && let Some((start, mut container)) = self.open.pop()
            && (depth == 0 || container.children >= MIN_CHILDREN)
        {
            container.checkpoints.shrink_to_fit();
            self.index.containers.insert(start, container);
        }
    }

    pub fn tick(&mut self, bytes_read: u64) -> Flow {
        (self.progress)(bytes_read)
    }

    pub fn finish(self) -> OffsetIndex {
        self.index
    }
}

pub(super) fn io_error(offset: u64, error: &std::io::Error) -> ReadError {
    ReadError {
        reason: Reason::Io,
        offset,
        line: 0,
        detail: format!("read failed ({})", error.kind()),
    }
}

pub(super) fn seek<R: Seek>(reader: &mut R, offset: u64) -> Result<(), ReadError> {
    reader
        .seek(SeekFrom::Start(offset))
        .map(|_| ())
        .map_err(|e| io_error(offset, &e))
}
