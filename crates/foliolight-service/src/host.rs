// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

use std::io;
use std::path::{Path, PathBuf};

/// What only the program around the service can do. Paths chosen by the user
/// come from here, never from the window.
pub trait Host: Send + Sync {
    fn choose_folder(&self) -> Option<PathBuf>;
    fn choose_file(&self) -> Option<PathBuf>;
    /// Ask where to save. The user can change the name and folder.
    fn choose_save(&self, file_name: &str, folder: Option<&Path>) -> Option<PathBuf>;
    /// Open with the default application. The path is already checked.
    fn open(&self, path: &Path) -> io::Result<()>;
    /// Show the file in File Explorer.
    fn reveal(&self, path: &Path) -> io::Result<()>;
    /// Show a page of the project in the browser. Never an address from a file.
    fn open_page(&self, _address: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn downloads(&self) -> Option<PathBuf>;
}
