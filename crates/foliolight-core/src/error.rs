// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

use std::fmt;

/// Why a file could not be read. Each has its own plain sentence in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    TooLarge,
    TooDeep,
    StringTooLong,
    NameTooLong,
    TooManyAttributes,
    /// An XML DTD. Blocked for safety.
    Dtd,
    /// An XML entity other than the five built-in ones. Blocked for safety.
    Entity,
    /// A YAML anchor or alias. Blocked for safety.
    Alias,
    /// Protected with a password.
    Locked,
    /// Not JSON, XML, YAML, CSV or a workbook.
    UnknownFormat,
    UnexpectedEnd,
    Syntax,
    Io,
}

/// A read failure with its position. Never contains file content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError {
    pub reason: Reason,
    pub offset: u64,
    pub line: u64,
    pub detail: String,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at line {}, byte {}",
            self.detail, self.line, self.offset
        )
    }
}

impl std::error::Error for ReadError {}
