// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Format recognition against the published schemas in the bundled pack.

#![allow(clippy::unwrap_used)]

use foliolight_core::Limits;
use foliolight_core::detect::{Difference, Format, Known, Recognition, SchemaSet, recognize};
use foliolight_core::document::Document;
use foliolight_core::parsers::node::Flow;
use foliolight_core::parsers::node::Kind;
use foliolight_core::parsers::root_scan::{Budget, root_fields};
use serde_json::{Map, Value, json};
use std::path::Path;

const URI: &str = "certificationPackageOverviewUri";

/// The required fields the build brief lists. The schema files are the
/// authority: this test fails if either changes.
const REQUIRED: &[(&str, &[&str])] = &[
    (
        "vulnerability-detail-report",
        &[URI, "reportPeriod", "vulnerabilities"],
    ),
    (
        "accepted-vulnerability-info",
        &[URI, "reportPeriod", "acceptedVulnerabilities"],
    ),
    (
        "historical-ver-activity",
        &[
            URI,
            "generatedAt",
            "activeVulnerabilities",
            "acceptedVulnerabilities",
        ],
    ),
    ("security-decision-record", &[URI, "fedRampRequirements"]),
    (
        "certification-package-overview",
        &[
            "serviceIdentification",
            "serviceProperties",
            "contactInformation",
        ],
    ),
    (
        "ongoing-certification-report",
        &[
            URI,
            "reportPeriod",
            "certificationDataChanges",
            "plannedCertificationDataChanges",
            "acceptedVulnerabilities",
            "transformativeChanges",
            "updatedRecommendations",
            "activeAgencies",
            "reportableIncidents",
        ],
    ),
    (
        "significant-change-notifications",
        &[URI, "changeType", "changeDescription"],
    ),
    (
        "incident-report",
        &[URI, "reportType", "providerTrackingId"],
    ),
    (
        "advisor-information",
        &[
            "advisorName",
            "logo",
            "serviceDescription",
            "contactInformation",
            "servicesOffered",
        ],
    ),
    (
        "assessor-information",
        &[
            "assessorName",
            "logo",
            "a2laId",
            "a2laAccreditationDate",
            "serviceDescription",
            "contactInformation",
            "servicesOffered",
        ],
    ),
];

fn schema_id(name: &str) -> String {
    format!("https://fedramp.gov/schemas/fedramp-{name}-schema-2026-06-24.json")
}

fn known() -> Known {
    let folder =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/bundled/fedramp-json/structure");
    let mut set = SchemaSet::default();
    for entry in std::fs::read_dir(folder).unwrap() {
        let text = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(set.add(serde_json::from_slice(&text).unwrap()));
    }
    let formats = REQUIRED
        .iter()
        .map(|(name, _)| set.format(&schema_id(name), name, name).unwrap())
        .collect();
    Known::new(set, formats)
}

fn formats() -> Vec<Format> {
    known().formats
}

/// A document with every required field, using the types the schema gives.
fn document(name: &str) -> Map<String, Value> {
    let fields = REQUIRED.iter().find(|r| r.0 == name).unwrap().1;
    let value = |field: &str| match (name, field) {
        ("certification-package-overview", "contactInformation") => json!([]),
        ("ongoing-certification-report", "acceptedVulnerabilities") => json!("None"),
        (
            _,
            "reportPeriod"
            | "plannedCertificationDataChanges"
            | "reportableIncidents"
            | "serviceIdentification"
            | "serviceProperties"
            | "contactInformation",
        ) => json!({}),
        (
            _,
            "vulnerabilities"
            | "acceptedVulnerabilities"
            | "activeVulnerabilities"
            | "fedRampRequirements"
            | "servicesOffered"
            | "certificationDataChanges"
            | "transformativeChanges"
            | "updatedRecommendations"
            | "activeAgencies",
        ) => json!([]),
        _ => json!("text"),
    };
    fields.iter().map(|f| ((*f).to_owned(), value(f))).collect()
}

fn check(document: &Map<String, Value>, declared: Option<&str>) -> Recognition {
    let text = serde_json::to_vec(document).unwrap();
    let found = root_fields(text.as_slice(), &Limits::default(), &Budget::default()).unwrap();
    recognize(&found, declared, &formats())
}

fn only_candidate(result: Recognition) -> (String, Vec<Difference>) {
    match result {
        Recognition::LooksLike { mut candidates, .. } if candidates.len() == 1 => {
            let c = candidates.remove(0);
            (c.format, c.differences)
        }
        other => panic!("expected one candidate, got {other:?}"),
    }
}

#[test]
fn required_fields_come_from_the_schema_files() {
    for (format, (name, expected)) in formats().iter().zip(REQUIRED) {
        let mut expected = expected.to_vec();
        expected.sort_unstable();
        assert_eq!(format.required().collect::<Vec<_>>(), expected, "{name}");
    }
}

#[test]
fn every_top_level_type_is_resolved() {
    // Fails if a type could not be resolved through `$ref`, which would
    // silently weaken every type comparison.
    for format in formats() {
        let text = format!("{format:?}");
        assert!(!text.contains("kinds: []"), "unresolved type in {text}");
    }
}

#[test]
fn shared_fields_alone_decide_nothing() {
    let shared = json!({ URI: "https://example.com", "reportPeriod": {} });
    assert_eq!(
        check(shared.as_object().unwrap(), None),
        Recognition::NotRecognized
    );
    let unrelated = json!({ "findings": [], "title": "x" });
    assert_eq!(
        check(unrelated.as_object().unwrap(), None),
        Recognition::NotRecognized
    );
}

#[test]
fn an_extra_field_is_listed() {
    let mut report = document("vulnerability-detail-report");
    report.insert("vendorNotes".into(), json!("x"));
    let (format, differences) = only_candidate(check(&report, None));
    assert_eq!(format, "vulnerability-detail-report");
    assert_eq!(differences, [Difference::Unknown("vendorNotes".into())]);
}

#[test]
fn a_wrong_type_is_listed() {
    let mut report = document("vulnerability-detail-report");
    report.insert("vulnerabilities".into(), json!({}));
    let (format, differences) = only_candidate(check(&report, None));
    assert_eq!(format, "vulnerability-detail-report");
    let expected = Difference::WrongType {
        field: "vulnerabilities".into(),
        found: Kind::Object,
    };
    assert_eq!(differences, [expected]);
}

#[test]
fn a_file_that_fits_two_formats_is_a_tie() {
    let mut both = document("vulnerability-detail-report");
    both.extend(document("accepted-vulnerability-info"));
    match check(&both, None) {
        Recognition::LooksLike { candidates, .. } => assert_eq!(candidates.len(), 2),
        other => panic!("expected a tie, got {other:?}"),
    }
}

#[test]
fn a_declared_format_is_used_even_for_a_later_version() {
    let later = schema_id("incident-report").replace("2026-06-24", "2031-01-01");
    let report = document("incident-report");
    let expected = Recognition::Matches {
        format: "incident-report".into(),
    };
    assert_eq!(check(&report, Some(&later)), expected);
    let empty = Map::new();
    let (format, differences) = only_candidate(check(&empty, Some(&later)));
    assert_eq!((format.as_str(), differences.len()), ("incident-report", 3));
}

#[test]
fn every_format_is_recognized_without_a_declaration() {
    for (name, _) in REQUIRED {
        let expected = Recognition::Matches {
            format: (*name).to_owned(),
        };
        assert_eq!(check(&document(name), None), expected, "{name}");
    }
}

/// The field that decides the format comes after more than 5 MB of other data.
#[test]
fn a_late_deciding_field_is_found() {
    let mut report = document("vulnerability-detail-report");
    let deciding = report.remove("vulnerabilities").unwrap();
    let mut text = serde_json::to_string(&report).unwrap();
    text.pop();
    let padding = "Synthetic padding. ".repeat(300_000);
    text.push_str(&format!(
        r#","padding":"{padding}","vulnerabilities":{deciding}}}"#
    ));
    assert!(text.find(r#""vulnerabilities""#).unwrap() > 5 * 1024 * 1024);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("late.json");
    std::fs::write(&path, text).unwrap();
    let document = Document::open(&path, &Limits::default(), &mut |_| Flow::Continue)
        .unwrap()
        .unwrap();
    let found = known().examine(&document, &Budget::default()).unwrap();
    let (format, differences) = only_candidate(found.recognition);
    assert_eq!(format, "vulnerability-detail-report");
    assert_eq!(differences, [Difference::Unknown("padding".into())]);
}

#[derive(serde::Deserialize)]
struct Sample {
    path: std::path::PathBuf,
    /// The expected format, or none when it must not be recognized.
    format: Option<String>,
    /// JSON Pointers and the number of records expected at each.
    #[serde(default)]
    counts: std::collections::BTreeMap<String, usize>,
    /// Records under the first pointer that lack this field.
    #[serde(default)]
    lacking: Option<(String, String, usize)>,
}

/// Runs only where FOLIOLIGHT_LOCAL_SAMPLES names a JSON list of samples that
/// stay on that machine. Failures print the position in the list, not names.
#[test]
fn local_samples_are_recognized() {
    let Some(list) = std::env::var_os("FOLIOLIGHT_LOCAL_SAMPLES") else {
        eprintln!("skipped: FOLIOLIGHT_LOCAL_SAMPLES is not set");
        return;
    };
    let samples: Vec<Sample> = serde_json::from_slice(&std::fs::read(list).unwrap()).unwrap();
    assert!(!samples.is_empty());
    let known = known();
    for (i, sample) in samples.iter().enumerate() {
        let document = open(&sample.path);
        let findings = known.examine(&document, &Budget::default()).unwrap();
        assert_eq!(findings.issues.len(), 0, "sample {i} has differences");
        let expected = match &sample.format {
            Some(format) => Recognition::Matches {
                format: format.clone(),
            },
            None => Recognition::NotRecognized,
        };
        assert!(findings.recognition == expected, "sample {i}");
        let value = document
            .tree(document.root().unwrap().at)
            .unwrap()
            .unwrap()
            .to_json();
        for (pointer, count) in &sample.counts {
            let records = value.pointer(pointer).and_then(Value::as_array).unwrap();
            assert_eq!(records.len(), *count, "sample {i} count");
        }
        if let Some((pointer, field, count)) = &sample.lacking {
            let records = value.pointer(pointer).and_then(Value::as_array).unwrap();
            let lacking = records.iter().filter(|r| r.get(field).is_none()).count();
            assert_eq!(lacking, *count, "sample {i} lacking");
        }
    }
}

fn open(path: &Path) -> Document {
    Document::open(path, &Limits::default(), &mut |_| Flow::Continue)
        .unwrap()
        .unwrap()
}

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/formats")
}

#[test]
fn generated_files_of_every_format() {
    let known = known();
    for (name, _) in REQUIRED {
        let examine = |variant: &str| {
            let path = fixtures().join(name).join(format!("{variant}.json"));
            known.examine(&open(&path), &Budget::default()).unwrap()
        };
        for variant in ["valid", "no-schema", "future-version"] {
            let found = examine(variant);
            assert!(found.is_match(), "{name} {variant}: {found:?}");
            assert_eq!(
                found.other_version.is_some(),
                variant == "future-version",
                "{name} {variant}"
            );
        }
        for variant in ["missing-field", "wrong-type", "extra-field"] {
            let found = examine(variant);
            assert!(!found.is_match(), "{name} {variant}: {found:?}");
            let first = match &found.recognition {
                Recognition::Matches { format } => format.as_str(),
                Recognition::LooksLike { candidates, .. } => candidates[0].format.as_str(),
                Recognition::NotRecognized => "not recognized",
            };
            assert_eq!(first, *name, "{variant}");
        }
    }
}

#[test]
fn generated_ties_are_never_a_match() {
    let known = known();
    let folder = fixtures().join("ties");
    let list = std::fs::read(folder.join("expected.json")).unwrap();
    let list: Value = serde_json::from_slice(&list).unwrap();
    for case in list["cases"].as_array().unwrap() {
        let file = case["file"].as_str().unwrap();
        let found = known
            .examine(&open(&folder.join(file)), &Budget::default())
            .unwrap();
        let tied: Vec<_> = case["tiedFormats"].as_array().unwrap().iter().collect();
        match &found.recognition {
            Recognition::LooksLike { candidates, .. } => {
                for format in tied {
                    let listed = candidates.iter().any(|c| *format == c.format.as_str());
                    assert!(listed, "{file}: {format} in {candidates:?}");
                }
            }
            Recognition::NotRecognized => assert!(tied.is_empty(), "{file}"),
            Recognition::Matches { format } => panic!("{file} matched {format}"),
        }
    }
}
