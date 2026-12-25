// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Settings, stored as one YAML file that people can read. A bad value is
//! reported and replaced by its default, and the rest still applies. Settings
//! an administrator has locked always win.

use crate::Limits;
use crate::parsers::yaml;
use crate::paths::read_small;
use crate::trust::{self, TrustStore};
use crate::yaml_write::to_yaml;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const API_VERSION: &str = "foliolight/config/v1";
pub const POLICY_VERSION: &str = "foliolight/policy/v1";
pub const FILE: &str = "config.yaml";
pub const POLICY_FILE: &str = "foliolight-policy.yaml";
pub const PORTABLE_MARKER: &str = "foliolight.portable";
const MAX_BYTES: u64 = 4 * 1024 * 1024;

pub const MIN_TEXT_SCALE: u32 = 90;
pub const MAX_TEXT_SCALE: u32 = 160;

macro_rules! choices {
    ($name:ident { $($item:ident),+ }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { $($item),+ }
    };
}
choices!(FollowLinks { None, WithinRoot });
choices!(RemoteUrls {
    CopyOnly,
    ConfirmOpen
});
choices!(UnknownTypes { Confirm, Block });
choices!(Theme {
    System,
    Light,
    Dark
});
choices!(ReduceMotion { System, Always });
choices!(ExportFormat { Xlsx, Csv });
choices!(ExportValues { AsShown, Raw });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub rules: Map<String, Value>,
    #[serde(default = "yes")]
    pub use_library_file: bool,
    #[serde(default = "no_links")]
    pub follow_links: FollowLinks,
    /// Systems whose files have been reviewed, so a new one can be noticed.
    #[serde(default)]
    pub reviewed: Vec<String>,
}

fn yes() -> bool {
    true
}
fn no_links() -> FollowLinks {
    FollowLinks::None
}

/// Which files a chosen view applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingMatch {
    pub library: String,
    pub csp: String,
    /// Folder below the system folder.
    #[serde(default)]
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_glob: Option<String>,
    /// Only files directly in `folder`, not in folders below it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    #[serde(rename = "match")]
    pub matches: BindingMatch,
    /// The view's ID.
    pub schema: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Updates {
    pub check: bool,
    /// The user has answered whether to check.
    pub asked: bool,
    pub interval_hours: u32,
    pub timeout_seconds: u32,
    pub channel: String,
    pub download_folder: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Network {
    pub proxy: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    pub allow_extensions: Vec<String>,
    pub unknown_types: UnknownTypes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Links {
    pub remote_urls: RemoteUrls,
    pub launch: Launch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileLimits {
    #[serde(rename = "maxFileSizeMB")]
    pub max_file_size_mb: u32,
    #[serde(rename = "maxYamlSizeMB")]
    pub max_yaml_size_mb: u32,
    #[serde(rename = "maxDepth")]
    pub max_depth: u32,
    #[serde(rename = "maxAttachmentMB")]
    pub max_attachment_mb: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comments {
    pub author: String,
    pub store_excerpts: bool,
    /// Libraries where the user was told who can read comments.
    pub noticed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ui {
    pub theme: Theme,
    /// Percent, from 90 to 160 in steps of 10.
    pub text_scale: u32,
    pub reduce_motion: ReduceMotion,
    /// Show the numbers behind each chart instead of its bars.
    pub charts_as_tables: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Packs {
    pub drop_folders: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Switch {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenChecks {
    pub fit_notices: bool,
    pub structure_check: bool,
    pub dismissed_fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    pub enabled: bool,
    pub default_format: ExportFormat,
    pub default_values: ExportValues,
    pub about_file: bool,
    pub start_folder: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub libraries: Vec<Library>,
    pub updates: Updates,
    pub network: Network,
    pub links: Links,
    pub limits: FileLimits,
    pub comments: Comments,
    pub ui: Ui,
    pub packs: Packs,
    pub schema_bindings: Vec<Binding>,
    pub bundled_packs: BTreeMap<String, Switch>,
    pub open_checks: OpenChecks,
    pub export: Export,
}

impl Default for Config {
    fn default() -> Self {
        let allowed = [
            "pdf", "docx", "xlsx", "pptx", "vsdx", "txt", "csv", "md", "png", "jpg", "jpeg", "gif",
            "svg", "drawio",
        ];
        Self {
            libraries: Vec::new(),
            updates: Updates {
                check: false,
                asked: false,
                interval_hours: 24,
                timeout_seconds: 5,
                channel: "stable".into(),
                download_folder: String::new(),
            },
            network: Network {
                proxy: "system".into(),
            },
            links: Links {
                remote_urls: RemoteUrls::CopyOnly,
                launch: Launch {
                    allow_extensions: allowed.iter().map(|e| format!(".{e}")).collect(),
                    unknown_types: UnknownTypes::Confirm,
                },
            },
            limits: FileLimits {
                max_file_size_mb: 512,
                max_yaml_size_mb: 64,
                max_depth: 256,
                max_attachment_mb: 25,
            },
            comments: Comments {
                author: String::new(),
                store_excerpts: true,
                noticed: Vec::new(),
            },
            ui: Ui {
                theme: Theme::System,
                text_scale: 100,
                reduce_motion: ReduceMotion::System,
                charts_as_tables: false,
            },
            packs: Packs {
                drop_folders: Vec::new(),
            },
            schema_bindings: Vec::new(),
            bundled_packs: BTreeMap::new(),
            open_checks: OpenChecks {
                fit_notices: true,
                structure_check: true,
                dismissed_fields: Vec::new(),
            },
            export: Export {
                enabled: true,
                default_format: ExportFormat::Xlsx,
                default_values: ExportValues::AsShown,
                about_file: true,
                start_folder: "downloads".into(),
            },
        }
    }
}

fn is_pack_id(id: &str) -> bool {
    let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/');
    !id.is_empty() && id.len() <= 100 && id.chars().all(good)
}

impl Config {
    /// Rules that types alone cannot express.
    fn is_sensible(&self) -> bool {
        let scale = self.ui.text_scale;
        (MIN_TEXT_SCALE..=MAX_TEXT_SCALE).contains(&scale)
            && scale.is_multiple_of(10)
            && (1..=4096).contains(&self.limits.max_file_size_mb)
            && (1..=512).contains(&self.limits.max_yaml_size_mb)
            && (8..=256).contains(&self.limits.max_depth)
            && (1..=200).contains(&self.limits.max_attachment_mb)
            && (1..=60).contains(&self.updates.timeout_seconds)
            && self.updates.interval_hours >= 1
            && matches!(self.updates.channel.as_str(), "stable" | "prerelease")
            && matches!(self.export.start_folder.as_str(), "downloads" | "last-used")
            && self.bundled_packs.keys().all(|p| is_pack_id(p))
    }

    pub fn limits(&self) -> Limits {
        const MB: u64 = 1024 * 1024;
        Limits {
            max_file_bytes: u64::from(self.limits.max_file_size_mb) * MB,
            max_yaml_bytes: u64::from(self.limits.max_yaml_size_mb) * MB,
            max_depth: self.limits.max_depth as usize,
            ..Limits::default()
        }
    }

    pub fn is_pack_enabled(&self, pack: &str) -> bool {
        self.bundled_packs.get(pack).is_none_or(|s| s.enabled)
    }
}

/// Settings as loaded, with what was wrong and what is locked.
#[derive(Debug, Clone, Default)]
pub struct Loaded {
    pub config: Config,
    /// Setting names whose value could not be used.
    pub problems: Vec<String>,
    /// Setting names an administrator has fixed.
    pub locked: Vec<String>,
    pub trust: TrustPolicy,
}

/// What an administrator says about packs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustPolicy {
    pub preseed: TrustStore,
    pub allow_user_keys: bool,
    pub allow_unsigned: bool,
}

impl TrustPolicy {
    /// For a policy that is there and cannot be understood. It may have said
    /// no, or named keys that were withdrawn.
    fn nothing() -> Self {
        Self {
            preseed: TrustStore::default(),
            allow_user_keys: false,
            allow_unsigned: false,
        }
    }
}

impl Default for TrustPolicy {
    fn default() -> Self {
        Self {
            preseed: TrustStore::default(),
            allow_user_keys: true,
            allow_unsigned: true,
        }
    }
}

/// The `trust` part of a policy. What cannot be read allows nothing.
fn trust_policy(policy: &Value, folder: &Path, problems: &mut Vec<String>) -> TrustPolicy {
    if policy.get("apiVersion").and_then(Value::as_str) != Some(POLICY_VERSION) {
        return TrustPolicy::nothing();
    }
    let mut found = TrustPolicy::default();
    let Some(given) = policy.get("trust") else {
        return found;
    };
    if !given.is_object() {
        problems.push("policy trust".to_owned());
        return TrustPolicy::nothing();
    }
    let mut allows = |name: &str| match given.get(name) {
        None => true,
        Some(Value::Bool(allowed)) => *allowed,
        Some(_) => {
            problems.push(format!("policy trust.{name}"));
            false
        }
    };
    found.allow_user_keys = allows("allowUserKeys");
    found.allow_unsigned = allows("allowUnsignedPacks");
    if let Some(file) = given.get("preseedFile") {
        let path = file.as_str().map(|f| folder.join(f));
        // A file that is named and missing is a mistake, not an empty list.
        let path = path.filter(|p| p.is_file());
        match path.and_then(|p| trust::load(&p, MAX_BYTES).ok()) {
            Some(store) => found.preseed = store,
            None => {
                problems.push("policy trust.preseedFile".to_owned());
                return TrustPolicy::nothing();
            }
        }
    }
    found
}

fn parts(name: &str) -> Vec<&str> {
    // Pack names contain dots in theory, so only the known shape is split.
    match name
        .strip_prefix("bundledPacks.")
        .and_then(|rest| rest.strip_suffix(".enabled"))
    {
        Some(pack) => vec!["bundledPacks", pack, "enabled"],
        None => name.split('.').collect(),
    }
}

fn set(target: &mut Value, path: &[&str], value: Value) {
    let Some((last, folders)) = path.split_last() else {
        return;
    };
    let mut at = target;
    for name in folders {
        if !at.get(*name).is_some_and(Value::is_object) {
            at[*name] = json!({});
        }
        at = &mut at[*name];
    }
    at[*last] = value;
}

/// Leaves of the settings tree. Lists and free-form maps are single leaves.
fn leaves<'v>(value: &'v Value, name: &str, found: &mut Vec<(String, &'v Value)>) {
    match value {
        Value::Object(fields) if name.split('.').count() < 3 || name.is_empty() => {
            for (key, value) in fields {
                let name = if name.is_empty() {
                    key.clone()
                } else {
                    format!("{name}.{key}")
                };
                leaves(value, &name, found);
            }
        }
        _ => found.push((name.to_owned(), value)),
    }
}

fn apply(base: &mut Value, name: &str, value: &Value) -> bool {
    let mut candidate = base.clone();
    set(&mut candidate, &parts(name), value.clone());
    let good = serde_json::from_value::<Config>(candidate.clone()).is_ok_and(|c| c.is_sensible());
    if good {
        *base = candidate;
    }
    good
}

/// `None` when there is no file. An empty one has the value null.
fn read_yaml(path: &Path) -> io::Result<Option<Result<Value, ()>>> {
    let bytes = match read_small(path, MAX_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => return Ok(Some(Err(()))),
        Err(e) => return Err(e),
    };
    if bytes.trim_ascii().is_empty() {
        return Ok(Some(Ok(Value::Null)));
    }
    let parsed = yaml::parse(&bytes, &Limits::default());
    Ok(Some(parsed.map(|tree| tree.to_json()).map_err(|_| ())))
}

/// Combine settings and policy. Neither can stop the app from starting.
pub fn combine(user: Option<&Value>, policy: Option<&Value>) -> Loaded {
    let mut value = serde_json::to_value(Config::default()).unwrap_or_default();
    let mut problems = Vec::new();
    if let Some(user) = user {
        if user.get("apiVersion").is_some_and(|v| v != API_VERSION) || !user.is_object() {
            problems.push("apiVersion".to_owned());
        } else {
            let mut found = Vec::new();
            leaves(user, "", &mut found);
            for (name, leaf) in found {
                if !matches!(name.as_str(), "apiVersion" | "kind")
                    && !apply(&mut value, &name, leaf)
                {
                    problems.push(name);
                }
            }
        }
    }
    let mut locked = Vec::new();
    if let Some(policy) = policy {
        if policy.get("apiVersion").and_then(Value::as_str) != Some(POLICY_VERSION) {
            problems.push("policy".to_owned());
        }
        let fixed = policy.get("locked").and_then(Value::as_object);
        // A group stands for each setting listed in it.
        let mut each = Vec::new();
        for (name, wanted) in fixed.into_iter().flatten() {
            leaves(wanted, name, &mut each);
        }
        for (name, wanted) in each {
            if apply(&mut value, &name, wanted) {
                locked.push(name);
            } else {
                problems.push(format!("policy {name}"));
            }
        }
    }
    Loaded {
        config: serde_json::from_value(value).unwrap_or_default(),
        problems,
        locked,
        trust: TrustPolicy::default(),
    }
}

/// Load settings from `folder`, and policy from the first place that has one.
pub fn load(folder: Option<&Path>, policy_folders: &[PathBuf]) -> Loaded {
    let user = folder.map_or(Ok(None), |f| read_yaml(&f.join(FILE)));
    let policy = policy_folders
        .iter()
        .find_map(|f| Some((f, read_yaml(&f.join(POLICY_FILE)).transpose()?)));
    let (policy_folder, policy) = policy.unzip();
    let value = |read: &io::Result<Option<Result<Value, ()>>>| match read {
        Ok(Some(Ok(value))) => Some(value.clone()),
        _ => None,
    };
    let policy = policy.map(|p| p.map(Some));
    let policy_value = policy.as_ref().and_then(value);
    // Empty settings are no settings. An empty policy is a mistake.
    let settings = value(&user).filter(|v| !v.is_null());
    let mut loaded = combine(settings.as_ref(), policy_value.as_ref());
    if matches!(user, Err(_) | Ok(Some(Err(())))) {
        loaded.problems.push(FILE.to_owned());
    }
    if policy.is_some() && policy_value.is_none() {
        loaded.problems.push(POLICY_FILE.to_owned());
        loaded.trust = TrustPolicy::nothing();
    }
    if let (Some(folder), Some(policy)) = (policy_folder, &policy_value) {
        loaded.trust = trust_policy(policy, folder, &mut loaded.problems);
    }
    loaded
}

/// A policy can fix one setting or a group of them. A setting is locked if it,
/// the group it is in, or anything inside it is fixed.
pub fn is_locked(locked: &[String], name: &str) -> bool {
    let inside = |inner: &str, outer: &str| {
        inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    locked.iter().any(|l| inside(name, l) || inside(l, name))
}

/// One setting or a group of them, by name.
pub fn get(config: &Config, name: &str) -> Option<Value> {
    let value = serde_json::to_value(config).ok()?;
    let parts = parts(name);
    if let ["bundledPacks", pack, "enabled"] = parts[..]
        && is_pack_id(pack)
    {
        return Some(json!(config.is_pack_enabled(pack)));
    }
    let found = parts.iter().try_fold(&value, |at, key| at.get(*key));
    found.cloned()
}

/// Change some settings. Returns the names that were refused, because they
/// are locked or not valid, and changes nothing in that case.
pub fn change(loaded: &Loaded, changes: &Map<String, Value>) -> Result<Config, Vec<String>> {
    let mut value = serde_json::to_value(&loaded.config).unwrap_or_default();
    let refused: Vec<String> = changes
        .iter()
        .filter(|(name, new)| is_locked(&loaded.locked, name) || !apply(&mut value, name, new))
        .map(|(name, _)| name.clone())
        .collect();
    if refused.is_empty() {
        serde_json::from_value(value).map_err(|_| Vec::new())
    } else {
        Err(refused)
    }
}

/// Save settings. Only what differs from the defaults is written.
pub fn save(folder: &Path, config: &Config, locked: &[String]) -> io::Result<()> {
    let value = serde_json::to_value(config)?;
    let defaults = serde_json::to_value(Config::default())?;
    let mut found = Vec::new();
    leaves(&value, "", &mut found);
    let mut out = json!({"apiVersion": API_VERSION, "kind": "Config"});
    for (name, leaf) in found {
        let path = parts(&name);
        let default = path.iter().try_fold(&defaults, |at, key| at.get(*key));
        if default != Some(leaf) && !is_locked(locked, &name) {
            set(&mut out, &path, leaf.clone());
        }
    }
    std::fs::create_dir_all(folder)?;
    write_whole(&folder.join(FILE), to_yaml(&out).as_bytes())
}

/// A new name next to a file. One that could not be deleted is never in the
/// way of the next.
pub fn beside(path: &Path, ending: &str) -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{count}.{ending}", std::process::id()));
    path.with_file_name(name)
}

/// Replace a file in one step, so a crash never leaves half of it.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_through(path, |file| file.write_all(bytes))
}

/// The same for a file written bit by bit. On an error nothing is left.
pub fn write_through<T>(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<T>,
) -> io::Result<T> {
    let partial = beside(path, "tmp");
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)?;
        let written = write(&mut file)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&partial, path)?;
        Ok(written)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.ui.text_scale = 130;
        config.ui.theme = Theme::Dark;
        config.libraries.push(Library {
            id: "main".into(),
            name: "Agency packages".into(),
            path: "D:\\Packages".into(),
            rules: Map::new(),
            use_library_file: true,
            follow_links: FollowLinks::None,
            reviewed: vec!["Aster".into()],
        });
        config
            .bundled_packs
            .insert("foliolight/fedramp-json".into(), Switch { enabled: false });
        config.schema_bindings.push(Binding {
            matches: BindingMatch {
                library: "main".into(),
                csp: "Aster".into(),
                folder: "SSP".into(),
                document_type: None,
                file_glob: None,
                exact: false,
            },
            schema: "builtin:oscal/ssp".into(),
        });
        save(dir.path(), &config, &[]).unwrap();
        save(dir.path(), &config, &[]).unwrap();
        let loaded = load(Some(dir.path()), &[]);
        assert_eq!(loaded.problems, [""; 0]);
        assert_eq!(loaded.config, config);
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(
            !text.contains("maxDepth"),
            "defaults are not written: {text}"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn one_bad_value_does_not_spoil_the_rest() {
        let user = json!({"ui": {"textScale": 95, "theme": "dark"}, "limits": {"maxDepth": "deep"},
            "future": {"x": 1}});
        let loaded = combine(Some(&user), None);
        assert_eq!(loaded.config.ui.theme, Theme::Dark);
        assert_eq!(loaded.config.ui.text_scale, 100);
        assert_eq!(loaded.problems, ["ui.textScale", "limits.maxDepth"]);
    }

    #[test]
    fn policy_wins_and_cannot_be_changed() {
        let user = json!({"updates": {"check": true}});
        let policy = json!({"apiVersion": POLICY_VERSION, "locked": {
            "updates.check": false,
            "bundledPacks.foliolight/fedramp-json.enabled": false,
            "links.launch.unknownTypes": "block"
        }});
        let loaded = combine(Some(&user), Some(&policy));
        assert!(!loaded.config.updates.check);
        assert!(!loaded.config.is_pack_enabled("foliolight/fedramp-json"));
        assert_eq!(
            loaded.config.links.launch.unknown_types,
            UnknownTypes::Block
        );
        assert_eq!(loaded.locked.len(), 3);
        let on = |name: &str, value: Value| Map::from_iter([(name.to_owned(), value)]);
        assert_eq!(
            change(&loaded, &on("updates.check", json!(true))),
            Err(vec!["updates.check".to_owned()])
        );
        assert!(change(&loaded, &on("ui.textScale", json!(165))).is_err());
        let changed = change(&loaded, &on("ui.textScale", json!(160))).unwrap();
        assert_eq!(changed.ui.text_scale, 160);
    }

    #[test]
    fn locking_a_group_locks_each_setting_listed_in_it() {
        let policy = json!({"apiVersion": POLICY_VERSION, "locked": {
            "links.launch": {"unknownTypes": "block"}
        }});
        let loaded = combine(None, Some(&policy));
        assert_eq!(loaded.locked, ["links.launch.unknownTypes"]);
        assert_eq!(
            loaded.config.links.launch.unknown_types,
            UnknownTypes::Block
        );
        let mut links = serde_json::to_value(&loaded.config.links).unwrap();
        links["launch"]["unknownTypes"] = json!("confirm");
        for (name, value) in [
            ("links.launch.unknownTypes", json!("confirm")),
            ("links.launch", links["launch"].clone()),
            ("links", links.clone()),
        ] {
            let change_to = Map::from_iter([(name.to_owned(), value)]);
            // The value itself is fine. Only the lock refuses it.
            assert!(change(&combine(None, None), &change_to).is_ok(), "{name}");
            assert_eq!(change(&loaded, &change_to), Err(vec![name.to_owned()]));
        }
        assert!(is_locked(
            &["links.launch".into()],
            "links.launch.unknownTypes"
        ));
        assert!(!is_locked(&["links.launch".into()], "links.launcher"));
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &loaded.config, &loaded.locked).unwrap();
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!text.contains("unknownTypes"), "{text}");
    }

    #[test]
    fn unreadable_files_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "a: [").unwrap();
        std::fs::write(dir.path().join(POLICY_FILE), "a: &x 1").unwrap();
        let loaded = load(Some(dir.path()), &[dir.path().to_path_buf()]);
        assert_eq!(loaded.problems, [FILE, POLICY_FILE]);
        assert_eq!(loaded.config, Config::default());
        assert_eq!(loaded.trust, TrustPolicy::nothing());
    }

    #[test]
    fn a_policy_that_is_not_understood_allows_no_packs() {
        let dir = tempfile::tempdir().unwrap();
        let with = |text: &str| {
            std::fs::write(dir.path().join(POLICY_FILE), text).unwrap();
            load(None, &[dir.path().to_path_buf()])
        };
        let start = format!("apiVersion: {POLICY_VERSION}\n");
        assert_eq!(with(&start).trust, TrustPolicy::default());
        for text in [
            "",
            "  \n",
            "- a",
            "trust: {allowUnsignedPacks: true}",
            "apiVersion: foliolight/policy/v9\ntrust: {allowUnsignedPacks: true}",
            &format!("{start}trust: false"),
            &format!("{start}trust: "),
            &format!("{start}trust: [allowUnsignedPacks: true]"),
            &format!("{start}trust: {{preseedFile: missing.yaml}}"),
        ] {
            let loaded = with(text);
            assert_eq!(loaded.trust, TrustPolicy::nothing(), "{text}");
            assert_eq!(loaded.problems.len(), 1, "{text}: {:?}", loaded.problems);
        }
        // Empty settings are the defaults, and no mistake.
        std::fs::remove_file(dir.path().join(POLICY_FILE)).unwrap();
        std::fs::write(dir.path().join(FILE), "").unwrap();
        let loaded = load(Some(dir.path()), &[]);
        assert!(loaded.problems.is_empty());
    }
}
