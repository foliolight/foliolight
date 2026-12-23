// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Whether a part of a document says the same as before. Layout and the order
//! of fields do not count.

use crate::parsers::node::Kind;
use crate::tree::Tree;
use sha2::{Digest, Sha256};
use std::fmt::Write;

const EXCERPT: usize = 300;

/// A hash of what this part says.
pub fn fingerprint(tree: &Tree) -> String {
    let mut out = String::new();
    canonical(tree, &mut out);
    let digest = Sha256::digest(out.as_bytes());
    digest.iter().fold("sha256:".to_owned(), |mut text, b| {
        let _ = write!(text, "{b:02x}");
        text
    })
}

fn quoted(text: &str, out: &mut String) {
    // The escapes of `serde_json` are those of RFC 8785.
    out.push_str(&serde_json::to_string(text).unwrap_or_default());
}

fn list<'t>(
    items: impl Iterator<Item = &'t Tree>,
    (open, close): (char, char),
    out: &mut String,
    each: impl Fn(&Tree, &mut String),
) {
    out.push(open);
    for (i, item) in items.enumerate() {
        if i > 0 {
            out.push(',');
        }
        each(item, out);
    }
    out.push(close);
}

/// The name without its prefix, which in XML is only a short name for the
/// namespace.
fn local(tree: &Tree) -> &str {
    let name = tree.name.as_deref().unwrap_or_default();
    match tree.kind {
        Kind::Element | Kind::Attribute => name.rsplit(':').next().unwrap_or(name),
        _ => name,
    }
}

/// Order by UTF-16 units, as the RFC asks.
fn sorted(mut fields: Vec<&Tree>) -> Vec<&Tree> {
    let units = |t: &Tree| local(t).encode_utf16().collect();
    fields.sort_by_cached_key(|t| -> Vec<u16> { units(t) });
    fields
}

/// The form of RFC 8785 for JSON and YAML. XML becomes a list of its name,
/// its attributes and its content, without the space between elements.
fn canonical(tree: &Tree, out: &mut String) {
    let named = |t: &Tree, out: &mut String| {
        quoted(local(t), out);
        out.push(':');
        canonical(t, out);
    };
    match tree.kind {
        Kind::Object => {
            let mut fields = sorted(tree.children.iter().collect());
            // The last of a repeated key is the one that counts.
            fields.reverse();
            fields.dedup_by(|a, b| a.name == b.name);
            fields.reverse();
            list(fields.into_iter(), ('{', '}'), out, named);
        }
        Kind::Array => list(tree.children.iter(), ('[', ']'), out, canonical),
        Kind::Element => {
            out.push('[');
            quoted(local(tree), out);
            out.push(',');
            let (attributes, content): (Vec<_>, Vec<_>) = tree
                .children
                .iter()
                .partition(|c| c.kind == Kind::Attribute);
            let counts = |t: &&Tree| {
                let name = t.name.as_deref().unwrap_or_default();
                name != "xmlns" && !name.starts_with("xmlns:")
            };
            let attributes = attributes.into_iter().filter(counts).collect();
            list(sorted(attributes).into_iter(), ('{', '}'), out, named);
            out.push(',');
            let blank = |t: &&Tree| t.kind != Kind::Text || !t.text.trim().is_empty();
            list(
                content.into_iter().filter(blank),
                ('[', ']'),
                out,
                canonical,
            );
            out.push(']');
        }
        Kind::Text => quoted(tree.text.trim(), out),
        Kind::Null => out.push_str("null"),
        Kind::Bool => out.push_str(if tree.text.eq_ignore_ascii_case("true") {
            "true"
        } else {
            "false"
        }),
        Kind::Number => number(&tree.text, out),
        _ => quoted(&tree.text, out),
    }
}

/// `1.0`, `1` and `10e-1` are one number. Numbers with more digits than a
/// double holds keep the digits they have, so that a change in them shows.
fn number(text: &str, out: &mut String) {
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    match text.parse::<f64>() {
        Ok(value) if digits <= 15 && value.is_finite() => {
            let _ = write!(out, "{}", if value == 0.0 { 0.0 } else { value });
        }
        _ => out.push_str(text),
    }
}

/// The start of what this part says, for people.
pub fn excerpt(tree: &Tree) -> String {
    let mut out = String::new();
    gather(tree, &mut out);
    let clean = |c: char| if c.is_whitespace() { ' ' } else { c };
    let text: String = out.chars().map(clean).filter(|c| !c.is_control()).collect();
    let text = text.split(' ').filter(|w| !w.is_empty());
    let text = text.collect::<Vec<_>>().join(" ");
    if text.chars().count() <= EXCERPT {
        return text;
    }
    let cut: String = text.chars().take(EXCERPT - 3).collect();
    format!("{}...", cut.trim_end())
}

fn gather(tree: &Tree, out: &mut String) {
    if out.len() > EXCERPT * 8 {
        return;
    }
    if tree.kind == Kind::Element || !tree.is_container() {
        if let Some(text) = tree.scalar() {
            out.extend(text.chars().take(EXCERPT * 2));
        }
        return;
    }
    for child in &tree.children {
        if !out.is_empty() && !out.ends_with(' ') {
            out.push_str("; ");
        }
        if let (Some(name), false) = (&child.name, child.is_container()) {
            out.push_str(name);
            out.push_str(": ");
        }
        gather(child, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;
    use crate::document::{Format, from_text};

    fn of(text: &str, format: Format) -> Tree {
        let document = from_text(text, format, &Limits::default()).unwrap();
        let root = document.root().unwrap();
        document.tree(root.at).unwrap().unwrap()
    }

    fn same(a: (&str, Format), b: (&str, Format)) -> bool {
        fingerprint(&of(a.0, a.1)) == fingerprint(&of(b.0, b.1))
    }

    #[test]
    fn only_what_it_says_counts() {
        let first = (
            r#"{"b": [1, 2.50], "a": "x\u00e9", "n": null}"#,
            Format::Json,
        );
        let moved = (
            "{\n \"n\":null,\"a\":\"xé\",\n\"b\":[1.0,2.5]}",
            Format::Json,
        );
        assert!(same(first, moved));
        assert!(same(first, ("a: xé\nn: null\nb: [1, 2.5]\n", Format::Yaml)));
        assert!(!same(
            first,
            (r#"{"b":[2.5,1],"a":"xé","n":null}"#, Format::Json)
        ));
        // Text is not a number, and long numbers keep their digits.
        assert!(!same(
            (r#"{"a":1}"#, Format::Json),
            (r#"{"a":"1"}"#, Format::Json)
        ));
        let long = |n| format!(r#"{{"a":{n}}}"#);
        let (a, b) = (long("90071992547409931"), long("90071992547409932"));
        assert!(!same((&a, Format::Json), (&b, Format::Json)));
    }

    #[test]
    fn canonical_json_is_that_of_the_rfc() {
        let mut out = String::new();
        let text = r#"{"\u20ac":"Euro","\r":"CR","1":"One","\ud83d\ude00":"Smiley","\ufb33":"Dalet","a":-0.0,"b":true}"#;
        canonical(&of(text, Format::Json), &mut out);
        let expected = "{\"\\r\":\"CR\",\"1\":\"One\",\"a\":0,\"b\":true,\"€\":\"Euro\",\"😀\":\"Smiley\",\"\u{fb33}\":\"Dalet\"}";
        assert_eq!(out, expected);
    }

    #[test]
    fn xml_ignores_space_between_elements_and_prefixes() {
        let a = ("<a x='1' y='2'><b>t</b></a>", Format::Xml);
        let b = (
            "<o:a xmlns:o='u' y='2' x='1'>\n  <o:b> t </o:b>\n</o:a>",
            Format::Xml,
        );
        assert!(same(a, b));
        assert!(same(
            ("<o:a xmlns:o='u' o:k='1' b='2'/>", Format::Xml),
            ("<p:a xmlns:p='u' b='2' p:k='1'/>", Format::Xml)
        ));
        assert!(!same(a, ("<a x='1' y='2'><b>u</b></a>", Format::Xml)));
        assert!(!same(a, ("<a x='1' y='3'><b>t</b></a>", Format::Xml)));
    }

    #[test]
    fn an_excerpt_is_short_and_on_one_line() {
        let tree = of(
            "{\"title\":\"One\\ntwo\",\"more\":{\"n\":3},\"list\":[\"x\"]}",
            Format::Json,
        );
        assert_eq!(excerpt(&tree), "title: One two; n: 3; x");
        let long = format!("{{\"a\":\"{}\"}}", "word ".repeat(200));
        let cut = excerpt(&of(&long, Format::Json));
        assert!(
            cut.chars().count() <= 300 && cut.ends_with("word..."),
            "{cut}"
        );
    }
}
