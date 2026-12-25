// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Whether a view is for a given file.

use crate::ReadError;
use crate::document::{Document, Format};
use crate::fpath::Path as FPath;
use crate::oscal::Oscal;
use crate::parsers::node::Flow;
use crate::parsers::root_scan::RootFields;
use globset::GlobMatcher;
use semver::{Version, VersionReq};

#[derive(Debug, Clone, Default)]
pub struct Match {
    /// Empty means any.
    pub formats: Vec<Format>,
    pub document_types: Vec<String>,
    pub all: Vec<Rule>,
    pub any: Vec<Rule>,
}

#[derive(Debug, Clone)]
pub enum Rule {
    /// The file was recognized as this format, from its structure.
    Structure(String),
    Oscal {
        model: String,
        versions: Option<VersionReq>,
    },
    RootKey(String),
    RootElement {
        name: String,
        namespace: Option<String>,
    },
    JsonSchemaId(GlobMatcher),
    CsvHeaders {
        names: Vec<String>,
        exactly: bool,
    },
    Exists(FPath),
    Equals(FPath, String),
    FileGlob(Vec<GlobMatcher>),
    DocumentTypes(Vec<String>),
}

/// What is known about a file before any view is chosen.
pub struct Facts<'d> {
    pub document: &'d Document,
    pub file_name: &'d str,
    pub document_type: Option<&'d str>,
    pub oscal: Option<&'d Oscal>,
    pub root: &'d RootFields,
    /// The file's own `$schema`, compared as text only.
    pub declared: Option<&'d str>,
    /// Formats this file has the structure of.
    pub structures: &'d [String],
}

/// Records looked at for `exists` and `equals`. A view that needs more than
/// this to be recognized would be slow for every file.
const LOOK: usize = 200;

fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

impl Rule {
    fn fits(&self, facts: &Facts<'_>) -> Result<bool, ReadError> {
        let first_root = || facts.root.fields.first();
        Ok(match self {
            Self::Structure(id) => facts.structures.contains(id),
            Self::Oscal { model, versions } => facts.oscal.is_some_and(|o| {
                let version = Version::parse(&o.version).ok();
                let fits = |wanted: &VersionReq| version.is_some_and(|v| wanted.matches(&v));
                o.model == model && versions.as_ref().is_none_or(fits)
            }),
            Self::RootKey(key) => {
                facts.document.format != Format::Xml
                    && facts.root.fields.iter().any(|f| f.name == *key)
            }
            Self::RootElement { name, namespace } => {
                let found = first_root().map(|f| f.name.rsplit(':').next().unwrap_or(&f.name));
                if facts.document.format != Format::Xml || found != Some(name.as_str()) {
                    return Ok(false);
                }
                let Some(namespace) = namespace else {
                    return Ok(true);
                };
                let root = facts.document.root()?;
                let mut names = root.attributes.iter();
                names.any(|(key, value)| key.starts_with("xmlns") && value == namespace)
            }
            Self::JsonSchemaId(glob) => facts.declared.is_some_and(|d| glob.is_match(d)),
            Self::CsvHeaders { names, exactly } => {
                let Some(table) = facts.document.table() else {
                    return Ok(false);
                };
                let has = |name: &String| table.columns.iter().any(|c| same_name(c, name));
                names.iter().all(has) && (!exactly || names.len() == table.columns.len())
            }
            Self::Exists(path) => look(facts.document, path, &mut |_| true)?,
            Self::Equals(path, value) => look(facts.document, path, &mut |text| {
                text == Some(value.as_str())
            })?,
            Self::FileGlob(globs) => globs.iter().any(|g| g.is_match(facts.file_name)),
            Self::DocumentTypes(types) => in_types(types, facts),
        })
    }
}

fn in_types(types: &[String], facts: &Facts<'_>) -> bool {
    let own = facts.document_type;
    own.is_some_and(|own| types.iter().any(|t| same_name(t, own)))
}

fn look(
    document: &Document,
    path: &FPath,
    fits: &mut dyn FnMut(Option<&str>) -> bool,
) -> Result<bool, ReadError> {
    let mut found = false;
    let mut looked = 0;
    document.records(path, &mut |record| {
        looked += 1;
        found = fits(record.scalar().as_deref());
        if found || looked >= LOOK {
            Flow::Stop
        } else {
            Flow::Continue
        }
    })?;
    Ok(found)
}

impl Match {
    pub fn fits(&self, facts: &Facts<'_>) -> Result<bool, ReadError> {
        if !self.formats.is_empty() && !self.formats.contains(&facts.document.format)
            || !self.document_types.is_empty() && !in_types(&self.document_types, facts)
        {
            return Ok(false);
        }
        for rule in &self.all {
            if !rule.fits(facts)? {
                return Ok(false);
            }
        }
        for rule in &self.any {
            if rule.fits(facts)? {
                return Ok(true);
            }
        }
        // A view with no rules is only used when someone chooses it.
        Ok(self.any.is_empty() && !self.all.is_empty())
    }
}
