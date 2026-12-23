// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Comments that follow what they are about from one version to the next.

#![allow(clippy::unwrap_used)]

use foliolight_core::Limits;
use foliolight_core::comments::{
    Anchor, Finder, Keyed, Kind, Made, Shared, State, Store, make, to_csv, to_json, to_markdown,
};
use foliolight_core::document::{Document, Format, from_text};
use foliolight_core::fpath::Path as FPath;
use foliolight_core::parsers::node::Flow;
use std::path::Path;

fn open(relative: &str) -> Document {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library");
    let path = root.join(relative);
    let opened = Document::open(&path, &Limits::default(), &mut |_| Flow::Continue);
    let document = opened.unwrap().unwrap();
    document.build_index(&mut |_| Flow::Continue).unwrap();
    document
}

fn text(text: &str, format: Format) -> Document {
    let document = from_text(text, format, &Limits::default()).unwrap();
    document.build_index(&mut |_| Flow::Continue).unwrap();
    document
}

fn on(document: &Document, address: &str) -> Made {
    make(&mut Finder::new(document), true, &[], address)
        .unwrap()
        .unwrap()
}

/// The state of a comment in another document, and where it is there.
fn find(made: &Made, document: &Document) -> (State, String) {
    let mut finder = Finder::new(document);
    let found = finder
        .resolve(&made.anchor, made.fingerprint.as_deref())
        .unwrap();
    let steps = found.way.iter().map(|(_, n)| n.step.as_str());
    let steps: Vec<_> = steps.filter(|s| !s.is_empty()).collect();
    (found.state, steps.join("/"))
}

const POAM: &str = "Cobalt Example Systems/POAM";

#[test]
fn comments_follow_items_through_three_versions() {
    let one = open(&format!("{POAM}/poam-v1-2026-07.yaml"));
    let later = ["poam-v2-2026-08.yaml", "poam-v3-2026-09.yaml"];
    let later = later.map(|n| open(&format!("{POAM}/{n}")));
    let items = "/plan-of-action-and-milestones/poam-items";
    let mut seen = Vec::new();
    for i in 0.. {
        let address = format!("{items}/{i}");
        if one.find(&address).unwrap().is_none() {
            break;
        }
        let made = on(&one, &address);
        assert_eq!(made.anchor.kind, Kind::OscalUuid);
        assert_eq!(find(&made, &one).0, State::Attached);
        for document in &later {
            let (state, place) = find(&made, document);
            // What the files say, compared without the code under test.
            let list = document.find(items).unwrap().unwrap();
            let list = document.tree(list.at).unwrap().unwrap().to_json();
            let of = |d: &serde_json::Value| d["uuid"].as_str().map(str::to_owned);
            let old = one.find(&address).unwrap().unwrap();
            let old = one.tree(old.at).unwrap().unwrap().to_json();
            let list = list.as_array().unwrap();
            let at = list.iter().position(|d| of(d) == of(&old));
            let expected = match at {
                None => (State::Orphaned, String::new()),
                Some(at) => {
                    let state = if list[at] == old {
                        State::Attached
                    } else {
                        State::Changed
                    };
                    (state, format!("{}/{at}", &items[1..]))
                }
            };
            assert_eq!((state, place), expected);
            seen.push(state);
        }
    }
    // The fixtures were made to have all three.
    for state in [State::Attached, State::Changed, State::Orphaned] {
        assert!(seen.contains(&state), "{state:?} in {seen:?}");
    }
}

const JSON: &str = r#"{"system-security-plan": {"uuid": "p1", "control-implementation":
 {"implemented-requirements": [
  {"uuid": "u1", "control-id": "ac-1", "remarks": "one"},
  {"uuid": "u2", "control-id": "ac-2", "remarks": "two", "props": [{"name": "a", "value": "b"}]}]}}}"#;
const XML: &str = r#"<system-security-plan uuid="p2"><control-implementation>
  <implemented-requirement uuid="u9" control-id="ac-2"><remarks>two</remarks></implemented-requirement>
  <implemented-requirement uuid="u8" control-id="ac-1"><remarks>one</remarks></implemented-requirement>
</control-implementation></system-security-plan>"#;

#[test]
fn a_control_is_found_in_the_other_format() {
    let json = text(JSON, Format::Json);
    let xml = text(XML, Format::Xml);
    let item = "/system-security-plan/control-implementation/implemented-requirements/1";
    let made = on(&json, &format!("{item}/remarks"));
    let anchor = &made.anchor;
    assert_eq!(
        (anchor.kind, anchor.value.as_str()),
        (Kind::OscalControlId, "ac-2")
    );
    assert_eq!(anchor.inside, "/remarks");
    assert_eq!(anchor.title(), "AC-2, remarks");
    assert_eq!(made.excerpt.as_deref(), Some("two"));
    // The place inside is written another way, so it leads to the control.
    let (state, place) = find(&made, &xml);
    assert_eq!(state, State::Changed);
    assert!(place.ends_with("implemented-requirement[0]"), "{place}");
    let whole = on(&xml, &format!("/{place}"));
    assert_eq!(whole.anchor.source, on(&json, item).anchor.source);
    let (state, back) = find(&whole, &json);
    assert_eq!(
        (state, format!("/{back}")),
        (State::Changed, item.to_owned())
    );
}

#[test]
fn the_document_itself_is_not_told_apart_by_its_uuid() {
    let json = text(JSON, Format::Json);
    let made = on(&json, "/system-security-plan/control-implementation");
    assert_eq!(made.anchor.kind, Kind::JsonPointer);
}

#[test]
fn places_without_an_identity_are_found_by_content_nearby() {
    let old = text(
        r#"{"list": [{"a": 1}, {"a": 2}, {"a/b~c": 3}]}"#,
        Format::Json,
    );
    let made = on(&old, "/list/1");
    let new = text(r#"{"list": [{"a": 0}, {"a": 1}, {"a": 2}]}"#, Format::Json);
    assert_eq!(find(&made, &new), (State::Relocated, "list/2".into()));
    let gone = text(r#"{"list": [{"a": 0}]}"#, Format::Json);
    assert_eq!(find(&made, &gone).0, State::Orphaned);
    let other = text(r#"{"list": [{"a": 0}, {"a": 9}]}"#, Format::Json);
    assert_eq!(find(&made, &other), (State::Changed, "list/1".into()));
}

#[test]
fn records_of_a_view_are_found_by_their_key() {
    let (source, key) = (
        FPath::parse("/list/*").unwrap(),
        FPath::parse("id").unwrap(),
    );
    let keyed = [Keyed {
        source: &source,
        key: &key,
    }];
    let old = text(
        r#"{"list": [{"id": "A", "t": 1}, {"id": "B", "t": 2}]}"#,
        Format::Json,
    );
    let made = make(&mut Finder::new(&old), false, &keyed, "/list/1/t");
    let made = made.unwrap().unwrap();
    assert_eq!(
        (made.anchor.kind, made.anchor.value.as_str()),
        (Kind::SchemaKey, "B")
    );
    let new = text(
        r#"{"list": [{"id": "B", "t": 2}, {"id": "C", "t": 2}]}"#,
        Format::Json,
    );
    assert_eq!(find(&made, &new), (State::Attached, "list/0/t".into()));
    // The same key twice does not say which one.
    let twice = text(r#"{"list": [{"id": "A"}, {"id": "A"}]}"#, Format::Json);
    let made = make(&mut Finder::new(&twice), false, &keyed, "/list/1")
        .unwrap()
        .unwrap();
    assert_eq!(made.anchor.kind, Kind::JsonPointer);
}

#[test]
fn rows_of_a_table() {
    let (source, key) = (
        FPath::parse("/rows/*").unwrap(),
        FPath::parse("id").unwrap(),
    );
    let old = text("id,note\nA,x\nB,y\n", Format::Csv);
    let new = text("id,note\nC,z\nA,x\nB,y\n", Format::Csv);
    let keyed = [Keyed {
        source: &source,
        key: &key,
    }];
    for (keyed, state) in [(&keyed[..], State::Attached), (&[], State::Relocated)] {
        let made = make(&mut Finder::new(&old), false, keyed, "/rows/1");
        let made = made.unwrap().unwrap();
        assert_eq!(find(&made, &new), (state, "rows/2".into()));
    }
}

#[test]
fn anchors_from_someone_else_do_no_harm() {
    let document = text(JSON, Format::Json);
    let mut finder = Finder::new(&document);
    for (kind, source, key, value) in [
        (Kind::SchemaKey, "/**/**/**", "**", "x"),
        (Kind::SchemaKey, "not [ a path", "", "x"),
        (Kind::OscalUuid, "", "", ""),
        (Kind::OscalControlId, "////", "control-id", "ac-2"),
        (Kind::JsonPointer, "", "", "no slash"),
        (Kind::JsonPointer, "", "", "/../../x"),
        (Kind::XmlPath, "", "", "/a[99999999999999999999]"),
    ] {
        let anchor = Anchor {
            kind,
            source: source.into(),
            key: key.into(),
            value: value.into(),
            ..Anchor::file()
        };
        let found = finder.resolve(&anchor, Some("sha256:00")).unwrap();
        assert_ne!(found.state, State::Attached, "{source}");
    }
    let whole = finder.resolve(&Anchor::file(), None).unwrap();
    assert!(whole.state == State::Attached && whole.way.is_empty());
}

#[test]
fn exports_hold_no_formulas_and_no_markup() {
    let store = Store::read(
        b"apiVersion: foliolight/comments/v1
kind: CommentStore
comments:
  - id: A
    anchor: {kind: file}
    author: '=cmd()'
    created: '2026-08-03T14:22:05Z'
    updated: '2026-08-03T14:22:05Z'
    status: accepted-risk
    severity: high
    tags: ['+1', b]
    excerpt: '# <b>x</b>'
    text: '@SUM(A1)'
",
    );
    let shared = [Shared {
        system: "-Aster [x](y)".into(),
        document_type: "SSP".into(),
        file: "a.json".into(),
        state: Some(State::Changed),
        address: "/a".into(),
        comment: store.unwrap().comments.remove(0),
    }];
    let table = String::from_utf8(to_csv(&shared, true).unwrap()).unwrap();
    assert!(table.starts_with("\u{feff}System,"));
    for safe in ["'-Aster", "'=cmd()", "'+1; b", "'@SUM(A1)"] {
        assert!(table.contains(safe), "{safe} in {table}");
    }
    let page = to_markdown(&shared, true);
    assert!(page.contains("## -Aster \\[x\\](y)"), "{page}");
    assert!(page.contains("#### Accepted risk"));
    assert!(page.contains("> \\# \\<b\\>x\\</b\\>"));
    assert!(!to_markdown(&shared, false).contains('>'));
    let json = to_json(&shared, false);
    assert_eq!(json["comments"][0]["resolved"]["state"], "changed");
    assert!(json["comments"][0].get("excerpt").is_none());
}
