// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

use foliolight_core::config::{FILE, Loaded, PORTABLE_MARKER, load};
use std::path::{Path, PathBuf};

/// Where settings live, and where an administrator's policy may be.
#[derive(Debug, Clone, Default)]
pub struct Folders {
    /// `None` keeps settings in memory only.
    pub data: Option<PathBuf>,
    /// Settings to read when they cannot be written.
    pub fixed: Option<PathBuf>,
    /// The web view's own files. They hold no package content.
    pub webview: Option<PathBuf>,
    pub policy: Vec<PathBuf>,
    pub portable: bool,
    /// A portable folder that cannot be written to.
    pub read_only: bool,
}

impl Folders {
    /// Settings and policy. Policy counts even with nowhere to save settings.
    pub fn load(&self) -> Loaded {
        load(self.readable(), &self.policy)
    }

    /// Where to read packs, keys and own views from. In a portable folder
    /// that cannot be written to they still count.
    pub fn readable(&self) -> Option<&Path> {
        self.data.as_deref().or(self.fixed.as_deref())
    }
}

/// Why `--config` cannot be used as given.
pub fn config_problem(config: &Path) -> Option<&'static str> {
    let other_name = config.file_name().is_none_or(|n| n != FILE);
    (config.is_file() && other_name)
        .then_some("Give the folder that holds config.yaml, or a file with that name.")
}

/// Work out the folders from `--config`, the program's own folder, and the
/// environment, in that order.
pub fn find(
    config: Option<&Path>,
    program: &Path,
    env: &dyn Fn(&str) -> Option<PathBuf>,
) -> Folders {
    let beside = program.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut policy = Vec::new();
    if let Some(shared) = env("ProgramData") {
        policy.push(shared.join("Foliolight"));
    }
    policy.push(beside.clone());
    if let Some(config) = config {
        // The flag names the settings file, or the folder it is in.
        let folder = if config.file_name().is_some_and(|n| n == FILE) {
            config.parent().unwrap_or(Path::new(".")).to_path_buf()
        } else {
            config.to_path_buf()
        };
        return Folders {
            webview: Some(folder.join("webview")),
            data: Some(folder),
            policy,
            ..Folders::default()
        };
    }
    // Inside a Mac app, "beside the program" is part of the app, which is
    // signed and not to be written to.
    if !beside.ends_with("Contents/MacOS") && beside.join(PORTABLE_MARKER).is_file() {
        let data = beside.join("data");
        let read_only = !is_writable(&data);
        return Folders {
            webview: Some(if read_only {
                std::env::temp_dir().join("Foliolight-webview")
            } else {
                data.join("webview")
            }),
            fixed: read_only.then(|| data.clone()),
            data: (!read_only).then_some(data),
            policy,
            portable: true,
            read_only,
        };
    }
    let home = |rest: &str| env("HOME").map(|h| h.join(rest));
    let data = env("APPDATA")
        .or_else(|| home("Library/Application Support"))
        .map(|p| p.join("Foliolight"));
    let local = env("LOCALAPPDATA").map(|p| p.join("Foliolight"));
    Folders {
        webview: local.or_else(|| data.clone()).map(|p| p.join("webview")),
        data,
        policy,
        ..Folders::default()
    }
}

fn is_writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".write-test-{}", std::process::id()));
    let written = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&probe, ""));
    let _ = std::fs::remove_file(probe);
    written.is_ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn each_place_in_turn() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("foliolight.exe");
        let env = |name: &str| match name {
            "APPDATA" => Some(PathBuf::from("roaming")),
            "LOCALAPPDATA" => Some(PathBuf::from("local")),
            "ProgramData" => Some(PathBuf::from("shared")),
            _ => None,
        };
        let normal = find(None, &program, &env);
        assert_eq!(normal.data, Some(Path::new("roaming").join("Foliolight")));
        assert_eq!(
            normal.webview,
            Some(Path::new("local/Foliolight/webview").into())
        );
        assert_eq!(normal.policy[0], Path::new("shared").join("Foliolight"));

        std::fs::write(dir.path().join(PORTABLE_MARKER), "").unwrap();
        let portable = find(None, &program, &env);
        assert_eq!(portable.data, Some(dir.path().join("data")));
        assert!(portable.portable && !portable.read_only);

        let bundle = dir.path().join("Foliolight.app/Contents/MacOS");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join(PORTABLE_MARKER), "").unwrap();
        assert!(!find(None, &bundle.join("foliolight"), &env).portable);

        let chosen = find(Some(Path::new("x/config.yaml")), &program, &env);
        assert_eq!(chosen.data, Some(PathBuf::from("x")));
    }
}
