// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Says which OSCAL model a document is, and in which version. This reads
//! names near the start of the file. It does not check the file.

use crate::ReadError;
use crate::document::{Document, Node};
use crate::parsers::node::Kind;
use std::time::Duration;

/// The name each model's document starts with, and what people call it.
const MODELS: &[(&str, &str)] = &[
    ("system-security-plan", "System Security Plan"),
    ("assessment-plan", "Assessment Plan"),
    ("assessment-results", "Assessment Results"),
    (
        "plan-of-action-and-milestones",
        "Plan of Action and Milestones",
    ),
    ("catalog", "Catalog"),
    ("profile", "Profile"),
    ("component-definition", "Component Definition"),
];
const LOOK: usize = 50;
const TIME: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Oscal {
    pub model: &'static str,
    pub title: &'static str,
    /// As the file states it, such as `1.1.2`.
    pub version: String,
}

/// An XML name without its namespace prefix.
fn local(node: &Node) -> Option<&str> {
    let name = node.name.as_deref()?;
    if node.kind == Kind::Element {
        return Some(name.rsplit(':').next().unwrap_or(name));
    }
    Some(name)
}

fn child(document: &Document, of: &Node, name: &str) -> Result<Option<Node>, ReadError> {
    if !matches!(of.kind, Kind::Object | Kind::Element) {
        return Ok(None);
    }
    let page = document.children(of.at, 0, LOOK, TIME)?;
    let named = |n: &Node| local(n) == Some(name);
    Ok(page.items.into_iter().find(named))
}

/// `None` when the document is not OSCAL. Both a known first name and
/// `metadata/oscal-version` are needed, since "profile" alone is a common word.
pub fn identify(document: &Document) -> Result<Option<Oscal>, ReadError> {
    let root = document.root()?;
    let tops = match root.kind {
        Kind::Element => vec![root],
        Kind::Object => document.children(root.at, 0, LOOK, TIME)?.items,
        _ => return Ok(None),
    };
    for top in tops {
        let named = MODELS.iter().find(|(name, _)| local(&top) == Some(*name));
        let Some(&(model, title)) = named else {
            continue;
        };
        let Some(metadata) = child(document, &top, "metadata")? else {
            continue;
        };
        let version = child(document, &metadata, "oscal-version")?.and_then(|n| n.preview);
        if let Some(version) = version {
            return Ok(Some(Oscal {
                model,
                title,
                version,
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;
    use crate::document::{Format, from_text};

    fn of(text: &str, format: Format) -> Option<(&'static str, String)> {
        let document = from_text(text, format, &Limits::default()).unwrap();
        identify(&document).unwrap().map(|o| (o.model, o.version))
    }

    #[test]
    fn every_format() {
        let found = Some(("catalog", "1.1.2".to_owned()));
        for (text, format) in [
            (
                r#"{"$schema": "x", "catalog": {"uuid": "u", "metadata": {"title": "t", "oscal-version": "1.1.2"}}}"#,
                Format::Json,
            ),
            (
                "<catalog><metadata><title>t</title><oscal-version>1.1.2</oscal-version></metadata></catalog>",
                Format::Xml,
            ),
            (
                "<o:catalog xmlns:o='u'><o:metadata><o:oscal-version>1.1.2</o:oscal-version></o:metadata></o:catalog>",
                Format::Xml,
            ),
            (
                "catalog:\n  metadata:\n    oscal-version: 1.1.2\n",
                Format::Yaml,
            ),
        ] {
            assert_eq!(of(text, format), found, "{text}");
        }
    }

    #[test]
    fn a_shared_name_is_not_enough() {
        for text in [
            r#"{"profile": {"name": "x"}}"#,
            r#"{"profile": "x"}"#,
            r#"{"a": {"profile": {"metadata": {"oscal-version": "1.1.2"}}}}"#,
            "[1]",
        ] {
            assert_eq!(of(text, Format::Json), None, "{text}");
        }
    }
}
