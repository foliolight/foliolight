// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The views that ship with the app, against generated files. Every number on
//! a dashboard must equal the one an independent Python script counted, and
//! must open exactly the rows it counts.

#![allow(clippy::unwrap_used)]

use foliolight_core::Limits;
use foliolight_core::dataset::{GroupKind, Grouping, Table};
use foliolight_core::detect::Recognition;
use foliolight_core::document::Document;
use foliolight_core::pack::{Files, Pack, Shelf, Trust, read};
use foliolight_core::parsers::node::Flow;
use foliolight_core::parsers::root_scan::Budget;
use foliolight_core::structure::Effort;
use foliolight_core::view::{Body, Chart, Facts, Section, View, Widget};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn pack(name: &str) -> Pack {
    let folder = root().join("packs/bundled").join(name);
    let mut found = Vec::new();
    for sub in ["", "views", "structure"] {
        let Ok(list) = std::fs::read_dir(folder.join(sub)) else {
            continue;
        };
        for entry in list.map(Result::unwrap) {
            if entry.path().is_file() {
                let name = entry.file_name().into_string().unwrap();
                let name = if sub.is_empty() {
                    name
                } else {
                    format!("{sub}/{name}")
                };
                found.push((name, std::fs::read(entry.path()).unwrap()));
            }
        }
    }
    let files: Files<'_> = found
        .iter()
        .map(|(n, b)| (n.clone(), b.as_slice()))
        .collect();
    read(&files, Trust::BuiltIn).unwrap()
}

fn shelf() -> Shelf {
    let shelf = Shelf::new(&[pack("fedramp-json")], &[]);
    assert_eq!(shelf.problems, []);
    shelf
}

fn open(path: &Path) -> Document {
    let go = &mut |_| Flow::Continue;
    let document = Document::open(path, &Limits::default(), go)
        .unwrap()
        .unwrap();
    document.build_index(go).unwrap();
    document
}

fn views_for(shelf: &Shelf, document: &Document) -> Vec<String> {
    let budget = Budget::default();
    let root = document.root_fields(&budget).unwrap();
    let findings = shelf.known.examine(document, &budget).unwrap();
    let structures = match findings.recognition {
        Recognition::Matches { format } => vec![format],
        _ => Vec::new(),
    };
    let facts = Facts {
        document,
        file_name: "file.json",
        document_type: None,
        oscal: None,
        root: &root,
        declared: None,
        structures: &structures,
    };
    let found = shelf.matching(&facts).unwrap();
    found.iter().map(|v| v.view.id.clone()).collect()
}

fn table(view: &View, dataset: &str, document: &Document) -> Table {
    let definition = &view.dataset(dataset).unwrap().definition;
    let table = Table::build(document, definition, 0, &mut |_| Flow::Continue);
    table.unwrap().unwrap()
}

/// Every format finds its own view and no other, and every name in that view's
/// paths is one the published schema uses.
#[test]
fn each_format_has_one_view() {
    let shelf = shelf();
    assert_eq!(shelf.known.formats.len(), 10);
    let structure = root().join("packs/bundled/fedramp-json/structure");
    let common = structure.join("fedramp-common-definitions-schema-2026-06-24.json");
    let common: Value = serde_json::from_slice(&std::fs::read(common).unwrap()).unwrap();
    for format in &shelf.known.formats {
        let file = root().join("fixtures/formats").join(&format.id);
        let document = open(&file.join("valid.json"));
        assert_eq!(
            views_for(&shelf, &document),
            [format!("foliolight/{}", format.id)]
        );
        let schema = shelf.known.schemas.get(&format.schema_id).unwrap();
        let text = format!("{schema}{common}");
        let view = &shelf
            .get(&format!("foliolight/{}", format.id))
            .unwrap()
            .view;
        let check = |path: &str| {
            for step in path.split('/').filter(|s| !matches!(*s, "" | "*" | ".")) {
                assert!(
                    text.contains(&format!("\"{step}\":")),
                    "{}: {path}",
                    view.id
                );
            }
        };
        for shown in &view.summary {
            check(shown.path.as_str());
        }
        for section in view.sections() {
            check(section.source.as_str());
            match &section.body {
                Body::Fields { fields } | Body::Cards { fields } => {
                    fields.iter().for_each(|f| check(f.path.as_str()));
                }
                Body::Table(table) => table.detail.iter().for_each(|f| check(f.path.as_str())),
                _ => {}
            }
        }
        for needed in view.fit.expected.iter().chain(&view.fit.required) {
            check(needed.path.as_str());
        }
    }
}

/// Compare one chart with the script's counts for the same field.
fn compare(table: &Table, widget: &Widget, expected: &Value) {
    let group = widget.group.clone().unwrap();
    let all = vec![true; table.len()];
    let mask = match &widget.filter {
        Some(filter) => table.select(filter).unwrap(),
        None => all,
    };
    let by = Grouping {
        field: group,
        bucket: widget.bucket,
        order: widget.order.clone(),
    };
    let groups = table.groups(&mask, &by, None, &widget.measure).unwrap();
    let mut total = 0;
    for found in &groups {
        let wanted = match found.kind {
            GroupKind::NotStated => &expected["missing"],
            GroupKind::Value => &expected["byValue"][&found.value],
            GroupKind::Unreadable => panic!("{}: a value could not be read", widget.label),
            GroupKind::Other => panic!("{}: values were put together", widget.label),
        };
        // A value listed in the view that no record has is shown as zero.
        let wanted = wanted.as_u64().unwrap_or(0);
        assert_eq!(
            found.rows as u64, wanted,
            "{}: {}",
            widget.label, found.value
        );
        let behind = table.select(&found.condition).unwrap();
        let rows = behind.iter().zip(&mask).filter(|(a, b)| **a && **b);
        assert_eq!(
            rows.count(),
            found.rows,
            "{}: {}",
            widget.label,
            found.value
        );
        total += found.rows;
    }
    assert_eq!(total, table.len(), "{}", widget.label);
    let values = expected["byValue"].as_object().unwrap().len();
    let shown = groups
        .iter()
        .filter(|g| g.kind == GroupKind::Value && g.rows > 0);
    assert_eq!(shown.count(), values, "{}", widget.label);
}

fn expected(format: &str) -> Value {
    let path = root().join(format!("fixtures/expected/format-{format}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn widgets(section: &Section) -> &[Widget] {
    match &section.body {
        Body::Dashboard { widgets, .. } => widgets,
        _ => &[],
    }
}

/// What the script calls each field.
fn script_name(field: &str) -> &str {
    match field {
        "rating" => "currentRating",
        "reachable" => "isInternetReachable",
        "exploitable" => "isLikelyExploitable",
        "exposure" => "exposureClass",
        "disposition" => "finalDisposition",
        "source" => "detectionSource",
        "detected" => "detectedMonth",
        other => other,
    }
}

#[test]
fn every_dashboard_number_agrees_with_the_script() {
    let shelf = shelf();
    let mut charts = 0;
    for (format, dataset, fields, total) in [
        (
            "vulnerability-detail-report",
            "records",
            "fields",
            "totalRecords",
        ),
        (
            "accepted-vulnerability-info",
            "records",
            "fields",
            "totalRecords",
        ),
        (
            "historical-ver-activity",
            "active",
            "activeFields",
            "totalActiveRecords",
        ),
        (
            "historical-ver-activity",
            "accepted",
            "acceptedFields",
            "totalAcceptedRecords",
        ),
    ] {
        let view = &shelf.get(&format!("foliolight/{format}")).unwrap().view;
        let file = root()
            .join("fixtures/formats")
            .join(format)
            .join("valid.json");
        let table = table(view, dataset, &open(&file));
        let expected = expected(format);
        assert_eq!(expected[total], table.len());
        let about = |s: &&&Section| s.dataset.as_deref() == Some(dataset);
        for section in view.sections().iter().filter(about) {
            for widget in widgets(section) {
                if let Some(group) = &widget.group {
                    compare(&table, widget, &expected[fields][script_name(group)]);
                    charts += 1;
                } else if let (Chart::Tile, Some(filter)) = (widget.chart, &widget.filter) {
                    let rows = table.select(filter).unwrap();
                    let rows = rows.iter().filter(|r| **r).count();
                    let wanted = match widget.label.as_str() {
                        "Overdue" => &expected[fields]["overdue"]["byValue"]["true"],
                        "No final disposition" => &expected[fields]["finalDisposition"]["missing"],
                        other => panic!("no expected count for {other}"),
                    };
                    assert_eq!(*wanted, rows, "{format}: {}", widget.label);
                    charts += 1;
                }
                // The parts of a bar are counted against the script too.
                if let (Some(group), Some(then)) = (&widget.group, &widget.then) {
                    let mut second = widget.clone();
                    second.group = Some(then.clone());
                    second.order.clone_from(&widget.then_order);
                    compare(&table, &second, &expected[fields][script_name(then)]);
                    let by = |field: &String| Grouping {
                        field: field.clone(),
                        bucket: None,
                        order: Vec::new(),
                    };
                    let all = vec![true; table.len()];
                    let measure = &widget.measure;
                    let groups = table.groups(&all, &by(group), Some(&by(then)), measure);
                    for bar in groups.unwrap() {
                        let parts: usize = bar.parts.iter().map(|p| p.rows).sum();
                        assert_eq!(parts, bar.rows);
                    }
                }
            }
        }
    }
    assert_eq!(charts, 4 * 9);
}

#[test]
fn a_decision_record_groups_by_family_and_counts_missing_status() {
    let shelf = shelf();
    let view = &shelf
        .get("foliolight/security-decision-record")
        .unwrap()
        .view;
    let file = root().join("fixtures/formats/security-decision-record/valid.json");
    let table = table(view, "requirements", &open(&file));
    let expected = expected("security-decision-record");
    assert_eq!(expected["totalRequirements"], table.len());
    let sections = view.sections();
    let chart = widgets(sections[0]).iter().find(|w| w.group.is_some());
    let mut chart = chart.unwrap().clone();
    compare(
        &table,
        &chart,
        &expected["fields"]["frrImplementationStatus"],
    );
    chart.group = Some("family".into());
    chart.order.clear();
    compare(&table, &chart, &expected["fields"]["frrIdFamily"]);
}

#[test]
fn files_of_scanners_and_build_tools_find_their_view_and_count_right() {
    let packs = ["fedramp-json", "oscal", "security-tools"].map(pack);
    let shelf = Shelf::new(&packs, &[]);
    assert_eq!(shelf.problems, []);
    for (format, file, counts, charts) in [
        ("sarif", "sarif/valid.sarif", "sarif", 7),
        ("cyclonedx", "cyclonedx/valid.json", "cyclonedx", 8),
        // The same content, so the same numbers.
        ("cyclonedx-xml", "cyclonedx-xml/valid.xml", "cyclonedx", 8),
        ("spdx", "spdx/valid.json", "spdx", 7),
        (
            "significant-change-list",
            "significant-change-list/valid.json",
            "significant-change-list",
            3,
        ),
    ] {
        let document = open(&root().join("fixtures/formats").join(file));
        let id = format!("foliolight/{format}");
        assert_eq!(views_for(&shelf, &document), [id.as_str()]);
        let view = &shelf.get(&id).unwrap().view;
        assert!(view.fits(&document).unwrap().missing.is_empty());
        let expected = expected(counts);
        let mut checked = 0;
        for section in view.sections() {
            let Some(dataset) = &section.dataset else {
                continue;
            };
            let table = table(view, dataset, &document);
            assert!(!table.is_empty(), "{format}: {dataset}");
            for widget in widgets(section) {
                if let Some(group) = &widget.group {
                    let wanted = &expected[dataset.as_str()];
                    assert_eq!(wanted["total"], table.len());
                    compare(&table, widget, &wanted["fields"][group.as_str()]);
                } else {
                    let rows = match &widget.filter {
                        Some(filter) => table.select(filter).unwrap(),
                        None => vec![true; table.len()],
                    };
                    let rows = rows.iter().filter(|r| **r).count();
                    let wanted = &expected["tiles"][widget.label.as_str()];
                    assert_eq!(*wanted, rows, "{format}: {}", widget.label);
                }
                checked += 1;
            }
        }
        assert_eq!(checked, charts, "{format}");
    }
}

#[test]
fn tool_files_written_other_ways_are_still_read() {
    let shelf = Shelf::new(&[pack("security-tools")], &[]);
    let folder = tempfile::tempdir().unwrap();
    let open_as = |name: &str, text: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, text).unwrap();
        open(&path)
    };
    // A rule of an extension is a rule too.
    let sarif = open_as(
        "a.sarif",
        r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "a",
            "rules": [{"id": "R1"}]}, "extensions": [{"name": "b",
            "rules": [{"id": "R2"}]}]}, "results": []}]}"#,
    );
    assert_eq!(views_for(&shelf, &sarif), ["foliolight/sarif"]);
    let view = &shelf.get("foliolight/sarif").unwrap().view;
    assert_eq!(table(view, "rules", &sarif).len(), 2);

    // Another prefix for the same namespace changes nothing.
    let xml = open_as(
        "b.xml",
        r#"<c:bom xmlns:c="http://cyclonedx.org/schema/bom/1.5"><c:components>
            <c:component type="library"><c:name>x</c:name></c:component>
            </c:components></c:bom>"#,
    );
    assert_eq!(views_for(&shelf, &xml), ["foliolight/cyclonedx-xml"]);
    let view = &shelf.get("foliolight/cyclonedx-xml").unwrap().view;
    assert_eq!(table(view, "components", &xml).len(), 1);

    let spdx = open_as(
        "c.json",
        r#"{"spdxVersion": "SPDX-2.3", "SPDXID": "SPDXRef-DOCUMENT", "packages": [
            {"name": "a", "licenseConcluded": "NONE"},
            {"name": "b", "licenseConcluded": "MIT"}]}"#,
    );
    assert_eq!(views_for(&shelf, &spdx), ["foliolight/spdx"]);
    let view = &shelf.get("foliolight/spdx").unwrap().view;
    let packages = table(view, "packages", &spdx);
    let tile = view.sections().into_iter().flat_map(widgets);
    let mut tile = tile.filter(|w| w.label == "No license concluded");
    let filter = tile.next().unwrap().filter.clone().unwrap();
    let chosen = packages.select(&filter).unwrap();
    assert_eq!(chosen, [true, false]);

    // A set of keys, and files that only look a little like one.
    let keys = open(&root().join("fixtures/formats/json-web-key-set/valid.json"));
    assert_eq!(views_for(&shelf, &keys), ["foliolight/json-web-key-set"]);
    let view = &shelf.get("foliolight/json-web-key-set").unwrap().view;
    assert!(view.fits(&keys).unwrap().missing.is_empty());
    assert_eq!(table(view, "keys", &keys).len(), 3);
    let other = open_as("d.json", r#"{"keys": [{"name": "front door"}]}"#);
    assert!(views_for(&shelf, &other).is_empty());
}

#[test]
fn only_a_list_of_change_notifications_gets_the_view_for_one() {
    let shelf = shelf();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.json");
    std::fs::write(&path, r#"{"notifications": [{"changeType": "x"}]}"#).unwrap();
    assert!(views_for(&shelf, &open(&path)).is_empty());
    let single = root().join("fixtures/formats/significant-change-notifications/valid.json");
    assert_eq!(
        views_for(&shelf, &open(&single)),
        ["foliolight/significant-change-notifications"]
    );
}

#[test]
fn every_bundled_view_passes_its_author_checks() {
    let packs = ["fedramp-json", "oscal", "security-tools"].map(pack);
    let others: Vec<&Value> = packs.iter().flat_map(Pack::views).collect();
    let mut checked = 0;
    for name in ["fedramp-json", "oscal", "security-tools"] {
        let folder = root().join("packs/bundled").join(name).join("views");
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let file = path.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&path).unwrap();
            let found = foliolight_core::view::check(&file, &bytes, &others);
            assert_eq!(found.errors, [], "{file}");
            assert_eq!(found.warnings, [], "{file}");
            checked += 1;
        }
    }
    assert_eq!(checked, 30);
}

#[test]
fn an_installed_pack_comes_before_the_views_of_the_app() {
    let mut signed = pack("fedramp-json");
    signed.trust = Trust::Signed;
    let shelf = Shelf::new(&[pack("oscal"), signed], &[]);
    let trusts: Vec<_> = shelf.views.iter().map(|v| v.trust).collect();
    let first_built_in = trusts.iter().position(|t| *t == Trust::BuiltIn).unwrap();
    assert!(first_built_in > 0);
    assert!(
        trusts[first_built_in..]
            .iter()
            .all(|t| *t == Trust::BuiltIn)
    );
}

/// The same files pass and fail here as with `xmllint --schema`.
#[test]
fn xml_files_are_compared_with_the_published_xml_schemas() {
    let shelf = Shelf::new(&[pack("oscal")], &[]);
    assert_eq!(shelf.problems, []);
    let library = root().join("fixtures/library/Brightwater Example Hosting");
    let cases = [
        ("01 - System Security Plan/ssp_v4.xml", "oscal-ssp", 3),
        ("POA and M/poam_v1.xml", "oscal-poam", 0),
        (
            "Assessment/2026-Q1/Plan/sap_v1.xml",
            "oscal-assessment-plan",
            0,
        ),
        (
            "Assessment/2026-Q1/Results/sar_v1.xml",
            "oscal-assessment-results",
            1,
        ),
        ("Other/catalog-baseline.xml", "oscal-catalog", 0),
        ("Other/profile-moderate.xml", "oscal-profile", 0),
        (
            "Other/component-definition.xml",
            "oscal-component-definition",
            0,
        ),
    ];
    for (file, format, differences) in cases {
        let document = open(&library.join(file));
        let found = shelf.known.xml_format(&document).unwrap();
        assert_eq!(found, Some(format), "{file}");
        let report = shelf
            .known
            .compare(&document, format, Effort::FULL)
            .unwrap()
            .unwrap();
        assert!(!report.incomplete_schema && !report.sampled, "{file}");
        let found = report.issues;
        assert_eq!(found.len(), differences, "{file}: {found:#?}");
        for issue in found {
            assert!(document.find(&issue.address).unwrap().is_some(), "{file}");
        }
    }
}
