// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! View packs as the window sees them. It never sends a path: folders are
//! chosen in the dialog of the system, or named as they were listed.

use crate::failure::{Answer, Failure};
use crate::packs::{self, Found, README, describe, describe_bundled};
use crate::{Service, read};
use foliolight_core::config::{Loaded, is_locked};
use foliolight_core::pack_folder::Checked;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const DROP_FOLDERS: &str = "packs.dropFolders";
const MAX_README: usize = 200_000;

/// A pack the user was shown and may install.
pub struct Candidate {
    path: PathBuf,
    sums: String,
}

#[derive(Deserialize)]
struct Which {
    id: String,
    version: String,
}

/// A pack as it was listed or shown, by its content.
#[derive(Deserialize)]
struct Exactly {
    sha256sums: String,
}

#[derive(Deserialize)]
struct Look {
    /// A pack in a shared folder. Without it the user chooses a folder.
    #[serde(default)]
    pack: Option<Exactly>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Install {
    /// What the window shows, in case another pack was looked at since.
    sha256sums: String,
    #[serde(default)]
    allow_unsigned: bool,
}

#[derive(Deserialize)]
struct Folder {
    /// As it was listed. Only a folder in the settings can be taken out.
    path: PathBuf,
}

fn with_readme(checked: &Checked) -> Value {
    let mut value = describe(checked);
    let text = checked
        .files
        .get(README)
        .map(|b| String::from_utf8_lossy(b));
    value["readme"] = json!(text.map(|t| t.chars().take(MAX_README).collect::<String>()));
    value
}

fn listed(found: &Found) -> Value {
    let mut value = match &found.result {
        Ok(checked) => with_readme(checked),
        Err(refusal) => packs::mistakes(refusal),
    };
    value["folder"] = json!(found.path);
    value["installed"] = json!(found.installed);
    value["active"] = json!(found.active);
    value["note"] = json!(found.note);
    value
}

impl Service {
    pub(crate) fn pack_call(&self, command: &str, args: Value) -> Answer<Value> {
        match command {
            "packs" => Ok(self.packs()),
            "packLook" => self.pack_look(&read(args)?),
            "packInstall" => self.pack_install(&read(args)?),
            "packRemove" => {
                let which: Which = read(args)?;
                packs::remove(&which.id, Some(&which.version), self.data())?;
                self.forget_shelf();
                Ok(Value::Null)
            }
            "packFolderAdd" => self.pack_folder_add(),
            "packFolderRemove" => {
                let path = read::<Folder>(args)?.path;
                self.change_folders(|folders| folders.retain(|f| *f != path))
            }
            _ => Err(Failure::with("unknown-command", command)),
        }
    }

    fn data(&self) -> Option<&Path> {
        self.folders.data.as_deref()
    }

    fn readable(&self) -> Option<&Path> {
        self.folders.readable()
    }

    /// A copy, so that no lock is held while folders are read.
    fn settings(&self) -> Loaded {
        self.state().settings.clone()
    }

    fn packs(&self) -> Value {
        let settings = self.settings();
        let found = packs::find(&settings, self.readable());
        // What is in a shared folder may have changed since the views loaded.
        self.forget_shelf();
        let folders = &settings.config.packs.drop_folders;
        let folders = folders
            .iter()
            .map(|f| json!({"path": f, "reachable": f.is_dir()}));
        json!({
            "bundled": describe_bundled(&settings),
            "packs": found.iter().map(listed).collect::<Vec<_>>(),
            "folders": folders.collect::<Vec<_>>(),
            "foldersLocked": is_locked(&settings.locked, DROP_FOLDERS),
            "unsignedAllowed": settings.trust.allow_unsigned,
        })
    }

    fn pack_look(&self, asked: &Look) -> Answer<Value> {
        let settings = self.settings();
        let path = if let Some(which) = &asked.pack {
            let found = packs::find(&settings, self.readable()).into_iter();
            let sums = |f: &Found| f.result.as_ref().ok().map(|c| c.sums.clone());
            let mut found = found.filter(|f| !f.installed);
            let found = found.find(|f| sums(f).as_ref() == Some(&which.sha256sums));
            found.ok_or_else(|| Failure::new("no-pack"))?.path
        } else {
            let Some(path) = self.host.choose_folder() else {
                return Ok(Value::Null);
            };
            path
        };
        self.state().candidate = None;
        let checked = packs::examine(&path, &settings, self.readable())?;
        self.state().candidate = Some(Candidate {
            path,
            sums: checked.sums.clone(),
        });
        Ok(with_readme(&checked))
    }

    /// Install the pack that was just shown, if it is still the same.
    fn pack_install(&self, asked: &Install) -> Answer<Value> {
        let settings = self.settings();
        let candidate = self.state().candidate.take();
        let candidate = candidate
            .filter(|c| c.sums == asked.sha256sums)
            .ok_or_else(|| Failure::new("pack-changed"))?;
        let sums = Some(candidate.sums.as_str());
        let unsigned = asked.allow_unsigned;
        let done = packs::install(
            &candidate.path,
            &settings,
            self.data(),
            unsigned,
            sums,
            None,
        )?;
        self.forget_shelf();
        Ok(describe(&done))
    }

    fn pack_folder_add(&self) -> Answer<Value> {
        let Some(folder) = self.host.choose_folder() else {
            return Ok(Value::Null);
        };
        self.change_folders(|folders| {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        })?;
        Ok(json!({"added": true}))
    }

    fn change_folders(&self, change: impl FnOnce(&mut Vec<PathBuf>)) -> Answer<Value> {
        let mut state = self.state();
        if is_locked(&state.settings.locked, DROP_FOLDERS) {
            return Err(Failure::with("setting-refused", DROP_FOLDERS));
        }
        let mut config = state.settings.config.clone();
        change(&mut config.packs.drop_folders);
        self.store(&mut state, config);
        Ok(Value::Null)
    }
}
