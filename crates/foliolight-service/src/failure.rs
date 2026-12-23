// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

use foliolight_core::ReadError;
use foliolight_core::archive::ArchiveError;
use foliolight_core::library::ListError;
use foliolight_core::paths::PathError;
use serde::Serialize;

/// Why a request failed. `code` picks a plain sentence in the window, and
/// `detail` is for the "Copy technical details" button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Failure {
    pub code: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
}

pub type Answer<T> = Result<T, Failure>;

impl Failure {
    pub fn new(code: &str) -> Self {
        Self::with(code, String::new())
    }

    pub fn with(code: &str, detail: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            detail: detail.into(),
            line: None,
            offset: None,
        }
    }
}

impl From<ReadError> for Failure {
    fn from(error: ReadError) -> Self {
        // `TooLarge` becomes `too-large`.
        let mut code = String::new();
        for c in format!("{:?}", error.reason).chars() {
            if c.is_uppercase() && !code.is_empty() {
                code.push('-');
            }
            code.push(c.to_ascii_lowercase());
        }
        Self {
            detail: error.to_string(),
            line: (error.line > 0).then_some(error.line),
            offset: Some(error.offset),
            code,
        }
    }
}

impl From<PathError> for Failure {
    fn from(error: PathError) -> Self {
        Self::new(match error {
            PathError::NotAllowed => "path-not-allowed",
            PathError::Link => "path-link",
            PathError::Outside => "path-outside",
            PathError::Missing => "path-missing",
        })
    }
}

impl From<ArchiveError> for Failure {
    fn from(error: ArchiveError) -> Self {
        Self::new(match error {
            ArchiveError::Damaged => "archive-damaged",
            ArchiveError::TooManyFiles => "archive-too-many",
            ArchiveError::TooLarge => "too-large",
            ArchiveError::Locked => "archive-locked",
            ArchiveError::Method => "archive-method",
            ArchiveError::Missing => "path-missing",
            ArchiveError::Denied => "denied",
            ArchiveError::Unreadable => "io",
        })
    }
}

impl From<ListError> for Failure {
    fn from(error: ListError) -> Self {
        match error {
            ListError::Path(error) => error.into(),
            ListError::TooDeep => Self::new("folder-too-deep"),
            ListError::Denied => Self::new("folder-denied"),
            ListError::Unreadable => Self::new("folder-unreadable"),
            ListError::Cancelled => Self::new("cancelled"),
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        let code = match error.kind() {
            std::io::ErrorKind::PermissionDenied => "denied",
            std::io::ErrorKind::NotFound => "path-missing",
            std::io::ErrorKind::FileTooLarge => "too-large",
            _ => "io",
        };
        Self::with(code, error.kind().to_string())
    }
}
