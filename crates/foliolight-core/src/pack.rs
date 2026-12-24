// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Packs: folders of views and published schemas. They hold data only.

use crate::Limits;
use crate::condition::Mistake;
use crate::detect::{Known, SchemaSet};
use crate::parsers::yaml;
use crate::view::{self, Facts, View};
use crate::xsd::Xsd;
use semver::Version;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::BTreeMap;

pub const API_VERSION: &str = "foliolight/schema-pack/v1";
pub const MANIFEST: &str = "pack.yaml";

/// A file's path in the pack, with slashes, and its content.
pub type Files<'f> = BTreeMap<String, &'f [u8]>;

/// How much a pack is trusted, most first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trust {
    BuiltIn,
    Signed,
    Pinned,
    Unsigned,
}

/// A format a pack describes with a published schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub id: String,
    pub name: String,
    /// The schema's own `$id`.
    pub schema_id: String,
    /// The XML Schema for its XML form, as written.
    pub xml: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Pack {
    pub id: String,
    pub name: String,
    pub version: Version,
    pub description: String,
    pub publisher: String,
    pub trust: Trust,
    pub formats: Vec<Described>,
    /// Every JSON file in the pack that has an `$id`.
    schemas: Vec<Value>,
    /// Views as written, with the file each is in.
    views: Vec<(String, Value)>,
}

impl Pack {
    /// Its views as written, which another view may build on.
    pub fn views(&self) -> impl Iterator<Item = &Value> {
        self.views.iter().map(|v| &v.1)
    }

    /// A format or published schema that both packs describe, each their own
    /// way. The same schema in both is fine.
    pub fn format_clash(&self, other: &Self) -> Option<String> {
        let format = self
            .formats
            .iter()
            .find(|f| other.formats.iter().any(|o| o.id == f.id));
        if let Some(format) = format {
            return Some(format.name.clone());
        }
        let id = |s: &Value| s.get("$id").and_then(Value::as_str).map(str::to_owned);
        let differs = |s: &&Value| {
            let mut same = other.schemas.iter().filter(|o| id(o) == id(s));
            same.any(|o| o != *s)
        };
        self.schemas.iter().find(differs).and_then(id)
    }

    /// Its views, with the file each is in.
    /// The published structures its formats are recognized by.
    pub fn structures(&self) -> &[Value] {
        &self.schemas
    }

    pub fn view_files(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.views.iter().map(|v| (v.0.as_str(), &v.1))
    }
}

fn mistake(at: impl Into<String>, message: impl Into<String>) -> Mistake {
    Mistake {
        at: at.into(),
        message: message.into(),
    }
}

/// Read a YAML or JSON file that belongs to a pack.
pub fn read_value(name: &str, bytes: &[u8]) -> Result<Value, Mistake> {
    let json = || serde_json::from_slice(bytes).ok();
    let yaml = || {
        let tree = yaml::parse(bytes, &Limits::default()).ok()?;
        Some(tree.to_json())
    };
    let found = if name.ends_with(".json") {
        json()
    } else {
        yaml()
    };
    found.ok_or_else(|| mistake(name, "This file could not be read."))
}

/// Read a pack. `files` is everything in its folder.
pub fn read(files: &Files<'_>, trust: Trust) -> Result<Pack, Vec<Mistake>> {
    let one = |m: Mistake| vec![m];
    let manifest = files.get(MANIFEST);
    let manifest = manifest.ok_or_else(|| one(mistake(MANIFEST, "This file is missing.")))?;
    let manifest = read_value(MANIFEST, manifest).map_err(one)?;
    let mut mistakes = Vec::new();
    let mut fail = |at: &str, message: &str| {
        mistakes.push(mistake(format!("{MANIFEST}{at}"), message));
    };
    if manifest.get("apiVersion").and_then(Value::as_str) != Some(API_VERSION) {
        fail(
            "/apiVersion",
            "This pack is for another version of Foliolight.",
        );
    }
    let text = |pointer: &str| {
        let found = manifest.pointer(pointer).and_then(Value::as_str);
        found.unwrap_or_default().to_owned()
    };
    let id = text("/metadata/id");
    let publisher = id.split_once('/').map(|p| p.0.to_owned());
    if publisher.is_none() {
        fail("/metadata/id", "Write the id like publisher/name.");
    }
    let version = Version::parse(&text("/metadata/version"));
    if version.is_err() {
        fail("/metadata/version", "Write the version like 1.2.0.");
    }
    let listed = |name: &str| {
        let list = manifest.get(name).and_then(Value::as_array);
        list.cloned().unwrap_or_default()
    };
    let mut formats = Vec::new();
    for (i, format) in listed("formats").iter().enumerate() {
        let part = |name: &str| format.get(name).and_then(Value::as_str);
        let (Some(id), Some(name), Some(file)) = (part("id"), part("name"), part("file")) else {
            let at = format!("/formats/{i}");
            fail(&at, "A format needs an id, a name and a file.");
            continue;
        };
        let xml = match part("xml") {
            Some(path) => {
                let text = files.get(path).and_then(|b| std::str::from_utf8(b).ok());
                let read = text.filter(|t| Xsd::parse(t.as_bytes(), &Limits::default()).is_some());
                if read.is_none() {
                    let at = format!("/formats/{i}/xml");
                    fail(&at, "This file is missing, or is not an XML Schema.");
                }
                read.map(str::to_owned)
            }
            None => None,
        };
        let schema = files.get(file).and_then(|b| read_value(file, b).ok());
        let own = schema.as_ref().and_then(|s| s.get("$id")?.as_str());
        match own {
            Some(own) => formats.push(Described {
                id: id.to_owned(),
                name: name.to_owned(),
                schema_id: own.to_owned(),
                xml,
            }),
            None => fail(
                &format!("/formats/{i}/file"),
                "This file is missing, or is not a schema with an $id.",
            ),
        }
    }
    let mut views = Vec::new();
    for (i, entry) in listed("schemas").iter().enumerate() {
        let path = entry.get("path").and_then(Value::as_str);
        let path = path.unwrap_or_default();
        match files.get(path) {
            Some(bytes) => match read_value(path, bytes) {
                Ok(value) => views.push((path.to_owned(), value)),
                Err(problem) => mistakes.push(problem),
            },
            None => mistakes.push(mistake(
                format!("{MANIFEST}/schemas/{i}/path"),
                "This file is missing.",
            )),
        }
    }
    // A view may only use its own publisher's name.
    for (path, view) in &views {
        let own = view.pointer("/metadata/id").and_then(Value::as_str);
        let space = own.and_then(|o| o.split_once('/')).map(|p| p.0);
        let built_in = trust == Trust::BuiltIn && space == Some("builtin:oscal");
        if space != publisher.as_deref() && !built_in {
            let at = format!("{path}/metadata/id");
            mistakes.push(mistake(at, "This id belongs to another publisher."));
        }
    }
    let schemas = files.iter().filter(|(name, _)| name.ends_with(".json"));
    let schemas = schemas.filter_map(|(name, bytes)| read_value(name, bytes).ok());
    let schemas = schemas.filter(|s| s.get("$id").is_some()).collect();
    match version {
        Ok(version) if mistakes.is_empty() => Ok(Pack {
            id,
            name: text("/metadata/name"),
            version,
            description: text("/metadata/description"),
            publisher: text("/metadata/publisher/name"),
            trust,
            formats,
            schemas,
            views,
        }),
        _ => Err(mistakes),
    }
}

/// A view that is ready to use, and where it comes from.
pub struct Installed {
    pub view: View,
    /// The pack, or `None` for the user's own.
    pub pack: Option<String>,
    pub trust: Trust,
}

/// Every view and format in use.
#[derive(Default)]
pub struct Shelf {
    pub views: Vec<Installed>,
    pub known: Known,
    /// Views that could not be used, with the file each is in.
    pub problems: Vec<(String, Vec<Mistake>)>,
}

impl Shelf {
    /// `own` holds the user's views, with the name of the file of each.
    pub fn new(packs: &[Pack], own: &[(String, Value)]) -> Self {
        Self::building_on(packs, own, &[])
    }

    /// The same, where `others` are views that these may extend and that are
    /// not to be on the shelf themselves.
    pub fn building_on(packs: &[Pack], own: &[(String, Value)], others: &[&Value]) -> Self {
        let mut schemas = SchemaSet::default();
        for schema in packs.iter().flat_map(|p| &p.schemas) {
            schemas.add(schema.clone());
        }
        let mut problems = Vec::new();
        let mut formats = Vec::new();
        let mut xml_schemas = Vec::new();
        for described in packs.iter().flat_map(|p| &p.formats) {
            let Described {
                id,
                name,
                schema_id,
                xml,
            } = described;
            match schemas.format(schema_id, id, name) {
                Some(format) => {
                    formats.push(format);
                    if let Some(xsd) = xml {
                        xml_schemas.push((id, xsd));
                    }
                }
                None => problems.push((
                    schema_id.clone(),
                    vec![mistake("", "This schema does not list its fields.")],
                )),
            }
        }
        let from_packs = packs.iter().flat_map(|p| {
            let each = p.views.iter();
            each.map(move |(file, value)| (file, value, Some(p)))
        });
        let mine = own.iter().map(|(file, value)| (file, value, None));
        let all: Vec<_> = from_packs.chain(mine).collect();
        let mut views = Vec::new();
        let base = all.iter().map(|a| a.1).chain(others.iter().copied());
        let base: Vec<&Value> = base.collect();
        for (file, value, pack) in &all {
            let whole = view::whole(value, &base);
            let (view, mistakes) = match whole {
                Ok(whole) => {
                    let (view, report) = view::parse(&whole);
                    (view, report.errors)
                }
                Err(problem) => (None, vec![problem]),
            };
            match view {
                Some(view) => views.push(Installed {
                    view,
                    pack: pack.map(|p| p.id.clone()),
                    trust: pack.map_or(Trust::BuiltIn, |p| p.trust),
                }),
                None => problems.push(((*file).clone(), mistakes)),
            }
        }
        // The user's own first, then by priority, trust and name.
        views.sort_by_cached_key(|v| {
            // The user's own, then installed packs, then the views that come
            // with the app.
            let tier = (
                v.pack.is_some(),
                v.pack.is_some() && v.trust == Trust::BuiltIn,
            );
            let place = (tier, Reverse(v.view.priority), v.trust);
            (place, v.pack.clone(), v.view.id.clone())
        });
        let mut known = Known::new(schemas, formats);
        for (id, xsd) in xml_schemas {
            known.add_xml(id, xsd);
        }
        Self {
            views,
            known,
            problems,
        }
    }

    pub fn get(&self, id: &str) -> Option<&Installed> {
        self.views.iter().find(|v| v.view.id == id)
    }

    /// Views for a file, best first.
    pub fn matching(&self, facts: &Facts<'_>) -> Result<Vec<&Installed>, crate::ReadError> {
        let mut found = Vec::new();
        for installed in &self.views {
            if installed.view.matches.fits(facts)? {
                found.push(installed);
            }
        }
        Ok(found)
    }
}
