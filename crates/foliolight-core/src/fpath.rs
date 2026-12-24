// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! FPath: a small path language over any format. It has no functions and no
//! expressions, so a view can never run code or take unbounded time.

use crate::parsers::node::Kind;
use crate::tree::Tree;

/// How deep `**` looks.
const MAX_DESCENT: usize = 32;
const MAX_LENGTH: usize = 1024;
const MAX_STEPS: usize = 64;
/// Most nodes one path may return.
const MAX_FOUND: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Name {
    Exact(String),
    Attribute(String),
    Any,
    Descendants,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Filter {
    Index(usize),
    Equals {
        attribute: bool,
        key: String,
        value: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    name: Name,
    filters: Vec<Filter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    text: String,
    absolute: bool,
    steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathError {
    /// Character position, from 0.
    pub at: usize,
    pub message: &'static str,
}

struct Reader<'a> {
    chars: std::iter::Peekable<std::iter::Enumerate<std::str::Chars<'a>>>,
    at: usize,
}

impl Reader<'_> {
    fn peek(&mut self) -> Option<char> {
        self.chars.peek().map(|c| c.1)
    }
    fn next(&mut self) -> Option<char> {
        let (at, c) = self.chars.next()?;
        self.at = at + 1;
        Some(c)
    }
    fn fail<T>(&self, message: &'static str) -> Result<T, PathError> {
        Err(PathError {
            at: self.at,
            message,
        })
    }

    /// A quoted text, or plain characters up to one in `stop`.
    fn word(&mut self, stop: &[char]) -> Result<(String, bool), PathError> {
        let mut word = String::new();
        if self.peek() == Some('"') {
            self.next();
            loop {
                match self.next() {
                    Some('"') => return Ok((word, true)),
                    Some('\\') => match self.next() {
                        Some(c @ ('"' | '\\')) => word.push(c),
                        _ => {
                            return self
                                .fail("Only quotes and backslashes can follow a backslash.");
                        }
                    },
                    Some(c) => word.push(c),
                    None => return self.fail("A closing quote is missing."),
                }
            }
        }
        while let Some(c) = self.peek() {
            if stop.contains(&c) {
                break;
            }
            word.push(c);
            self.next();
        }
        Ok((word, false))
    }

    fn step(&mut self) -> Result<Step, PathError> {
        let (word, quoted) = self.word(&['/', '['])?;
        let name = match word.as_str() {
            _ if quoted => Name::Exact(word),
            "" => return self.fail("A name is missing."),
            "*" => Name::Any,
            "**" => Name::Descendants,
            "#text" => Name::Text,
            _ if word.starts_with('@') && word.len() > 1 => Name::Attribute(word[1..].to_owned()),
            _ if word.contains(['*', '@', ']', '"', '(', ')']) => {
                return self.fail("Put names with special characters in quotes.");
            }
            _ => Name::Exact(word),
        };
        let mut filters = Vec::new();
        while self.peek() == Some('[') {
            self.next();
            let (mut key, quoted) = self.word(&['=', ']'])?;
            match self.next() {
                Some(']') if !quoted => match key.parse() {
                    Ok(index) => filters.push(Filter::Index(index)),
                    Err(_) => return self.fail("Use a number, or a name and a value."),
                },
                Some('=') => {
                    let (value, _) = self.word(&[']'])?;
                    if self.next() != Some(']') {
                        return self.fail("A closing bracket is missing.");
                    }
                    let attribute = !quoted && key.starts_with('@');
                    if attribute {
                        key.remove(0);
                    }
                    if key.is_empty() {
                        return self.fail("A name is missing.");
                    }
                    filters.push(Filter::Equals {
                        attribute,
                        key,
                        value,
                    });
                }
                _ => return self.fail("A closing bracket is missing."),
            }
        }
        Ok(Step { name, filters })
    }
}

impl Path {
    pub fn parse(text: &str) -> Result<Self, PathError> {
        let mut reader = Reader {
            chars: text.chars().enumerate().peekable(),
            at: 0,
        };
        if text.len() > MAX_LENGTH {
            return reader.fail("This path is too long.");
        }
        let absolute = reader.peek() == Some('/');
        if absolute {
            reader.next();
        }
        let mut steps = Vec::new();
        // "/" is the whole document and "." is the current record.
        if !(absolute && text.len() == 1 || text == ".") {
            loop {
                steps.push(reader.step()?);
                match reader.next() {
                    None => break,
                    Some('/') => {}
                    Some(_) => return reader.fail("A slash is missing."),
                }
            }
        }
        let descents = steps.iter().filter(|s| s.name == Name::Descendants);
        if steps.len() > MAX_STEPS || descents.count() > 2 {
            return reader.fail("This path has too many steps.");
        }
        Ok(Self {
            text: text.to_owned(),
            absolute,
            steps,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn is_absolute(&self) -> bool {
        self.absolute
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Whether this path could select something on the way that these names
    /// lead, going by the steps that each go down one level. The names are
    /// those below the document: in XML the first is the main element.
    pub fn may_lead_along<'n>(
        &self,
        mut names: impl Iterator<Item = Option<&'n str>>,
        elements: bool,
    ) -> bool {
        for step in &self.steps {
            let fits = match step.name {
                Name::Exact(_) => names.next().is_some_and(|n| step.matches_name(n, elements)),
                Name::Any => names.next().is_some(),
                // How far these go is not known from the names.
                _ => break,
            };
            if !fits {
                return false;
            }
        }
        true
    }

    /// Nodes this path selects, starting from `from`.
    pub fn select<'t>(&self, from: &'t Tree) -> Vec<&'t Tree> {
        select(from, &self.steps)
    }
}

impl serde::Serialize for Path {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&self.text)
    }
}

impl Step {
    pub(crate) fn is_plain_name(&self) -> bool {
        matches!(self.name, Name::Exact(_)) && self.filters.is_empty()
    }

    /// The step can be decided from one node, without its siblings.
    pub(crate) fn is_simple(&self) -> bool {
        self.name != Name::Descendants
            && !self.filters.iter().any(|f| matches!(f, Filter::Index(_)))
    }

    pub(crate) fn is_attribute(&self) -> bool {
        matches!(self.name, Name::Attribute(_))
    }

    /// `element` when the name is that of an XML element.
    pub(crate) fn matches_name(&self, name: Option<&str>, element: bool) -> bool {
        let Name::Exact(wanted) = &self.name else {
            return false;
        };
        name.is_some_and(|found| same_name(wanted, found, element))
    }

    pub(crate) fn name_matches(&self, tree: &Tree) -> bool {
        match &self.name {
            Name::Exact(_) => {
                tree.kind != Kind::Attribute
                    && self.matches_name(tree.name.as_deref(), tree.kind == Kind::Element)
            }
            // In JSON and YAML an attribute is the same as a key.
            Name::Attribute(name) => {
                tree.kind != Kind::Element && tree.name.as_deref() == Some(name)
            }
            Name::Any => !matches!(tree.kind, Kind::Attribute | Kind::Text),
            Name::Text => tree.kind == Kind::Text,
            Name::Descendants => false,
        }
    }

    pub(crate) fn matches(&self, tree: &Tree) -> bool {
        self.name_matches(tree) && self.filters.iter().all(|f| f.keeps(tree))
    }
}

/// Which prefix an XML file gives a namespace is its own choice, so a name
/// written without one matches an element with any.
fn same_name(wanted: &str, found: &str, element: bool) -> bool {
    let unprefixed = || found.rsplit_once(':').is_some_and(|f| f.1 == wanted);
    found == wanted || element && !wanted.contains(':') && unprefixed()
}

impl Filter {
    fn keeps(&self, tree: &Tree) -> bool {
        match self {
            Self::Index(_) => true,
            Self::Equals {
                attribute,
                key,
                value,
            } => tree.children.iter().any(|c| {
                let right_kind =
                    c.kind == Kind::Attribute || !attribute || tree.kind == Kind::Object;
                let element = c.kind == Kind::Element;
                let named = c
                    .name
                    .as_deref()
                    .is_some_and(|n| same_name(key, n, element));
                right_kind && named && c.scalar().as_deref() == Some(value)
            }),
        }
    }
}

/// Apply filters in order. An index on a JSON list picks from inside it. An
/// index on repeated XML elements picks among them.
fn filter<'t>(mut found: Vec<&'t Tree>, filters: &[Filter]) -> Vec<&'t Tree> {
    for filter in filters {
        let inside_lists = found.iter().all(|t| t.kind == Kind::Array);
        if inside_lists {
            found = found.iter().flat_map(|t| &t.children).collect();
        }
        match filter {
            Filter::Index(i) => found = found.get(*i).copied().into_iter().collect(),
            Filter::Equals { .. } => found.retain(|t| filter.keeps(t)),
        }
    }
    found
}

pub(crate) fn select<'t>(from: &'t Tree, steps: &[Step]) -> Vec<&'t Tree> {
    let mut current = vec![from];
    for step in steps {
        let mut next = Vec::new();
        for node in current {
            if step.name == Name::Descendants {
                descend(node, 0, &mut next);
            } else {
                let mut named: Vec<_> = node
                    .children
                    .iter()
                    .filter(|c| step.name_matches(c))
                    .collect();
                // A repeated JSON key counts once, as its last value.
                if node.kind == Kind::Object && step.name != Name::Any && named.len() > 1 {
                    named.drain(..named.len() - 1);
                }
                next.extend(filter(named, &step.filters));
            }
            if next.len() >= MAX_FOUND {
                next.truncate(MAX_FOUND);
                break;
            }
        }
        current = next;
    }
    current
}

/// `**` stands for the node itself and everything below it.
fn descend<'t>(node: &'t Tree, depth: usize, found: &mut Vec<&'t Tree>) {
    if found.len() >= MAX_FOUND {
        return;
    }
    found.push(node);
    if depth < MAX_DESCENT {
        for child in node.children.iter().filter(|c| c.is_container()) {
            descend(child, depth + 1, found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;
    use crate::tree::{from_json, from_xml};

    fn texts(tree: &Tree, path: &str) -> Vec<String> {
        let path = Path::parse(path).unwrap();
        path.select(tree)
            .iter()
            .filter_map(|t| t.scalar())
            .collect()
    }

    #[test]
    fn every_form() {
        let text = br#"{"props": [{"name": "status", "value": "done"}, {"name": "a b", "value": "x"}],
            "parties": ["p0", "p1"], "deep": {"er": {"remarks": "r1"}}, "remarks": "r0", "@odd/": 7}"#;
        let tree = from_json(text, 0, 1, &Limits::default()).unwrap();
        for (path, expected) in [
            ("props[name=status]/value", vec!["done"]),
            ("props[name=\"a b\"]/value", vec!["x"]),
            ("/props/*/name", vec!["status", "a b"]),
            ("props[1]/@value", vec!["x"]),
            ("parties[0]", vec!["p0"]),
            ("parties[5]", vec![]),
            ("**/remarks", vec!["r0", "r1"]),
            ("\"@odd/\"", vec!["7"]),
            ("missing/x", vec![]),
        ] {
            assert_eq!(texts(&tree, path), expected, "{path}");
        }
        assert_eq!(Path::parse(".").unwrap().select(&tree).len(), 1);
    }

    #[test]
    fn xml_forms() {
        let text = b"<r><prop name='s' value='v1'/><prop name='t' value='v2'/><title>T<b>i</b></title></r>";
        let tree = from_xml(text, 0, 1, &Limits::default()).unwrap();
        assert_eq!(texts(&tree, "prop[@name=t]/@value"), ["v2"]);
        assert_eq!(texts(&tree, "prop[1]/@name"), ["t"]);
        assert_eq!(texts(&tree, "title"), ["Ti"]);
        assert_eq!(texts(&tree, "title/#text"), ["T"]);
        let text = b"<r>\n <d>\n  <p>One <b>two</b></p>\n  <ul><li>a</li><li><p>b</p></li></ul>\n  </d><l>x</l><l>y</l></r>";
        let tree = from_xml(text, 0, 1, &Limits::default()).unwrap();
        assert_eq!(texts(&tree, "d"), ["One two\n\n- a\n- b"]);
        assert_eq!(tree.scalar().unwrap(), "One two\n\n- a\n- b\nx\ny");
    }

    #[test]
    fn a_path_is_ruled_out_by_its_first_names() {
        let leads = |path: &str, names: &[Option<&str>], elements| {
            let path = Path::parse(path).unwrap();
            path.may_lead_along(names.iter().copied(), elements)
        };
        let way = [Some("a"), Some("b"), None, Some("c")];
        for path in ["/", "/a", "/a/b/*/c", "/*/b", "/a/**/x", "/a/b[0]"] {
            assert!(leads(path, &way, false), "{path}");
        }
        for path in ["/b", "/a/c", "/a/c/*", "/a/b/*/x", "/*/x"] {
            assert!(!leads(path, &way, false), "{path}");
        }
        // The place is above what the path selects.
        assert!(!leads("/a/b", &[Some("a")], false));
        assert!(leads("/r/i", &[Some("n:r"), Some("n:i")], true));
    }

    #[test]
    fn mistakes_have_a_place_and_a_reason() {
        for (text, at) in [
            ("a//b", 2),
            ("a[", 2),
            ("a[x]", 4),
            ("a[x=1", 5),
            ("\"a", 2),
            ("a[0]b", 5),
            ("count(a)", 8),
            ("", 0),
            ("/a/", 3),
        ] {
            assert_eq!(Path::parse(text).unwrap_err().at, at, "{text}");
        }
        assert!(Path::parse(&"a/".repeat(5000)).is_err());
        assert!(Path::parse("**/a/**/b/**/c").is_err());
    }
}
