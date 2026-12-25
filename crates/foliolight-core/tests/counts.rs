// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Every count must equal the one an independent Python script made from the
//! same file, and every number must open exactly the rows it counts.

#![allow(clippy::unwrap_used)]

use foliolight_core::Limits;
use foliolight_core::condition::Condition;
use foliolight_core::dataset::{
    Bucket, Definition, Derived, Field, FieldType, GroupKind, Grouping, Measure, Origin, Table,
};
use foliolight_core::document::Document;
use foliolight_core::fpath::Path as FPath;
use foliolight_core::parsers::csv::Options;
use foliolight_core::parsers::node::Flow;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use FieldType::{Boolean, Date, Number, Text};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

struct Shape {
    source: &'static str,
    /// Field, where it is, its type, and the name in the expected counts.
    fields: &'static [(&'static str, &'static str, FieldType, &'static str)],
}

const PROGRAM: &[(&str, &str, FieldType, &str)] = &[
    ("rating", "currentRating", Number, "currentRating"),
    (
        "reachable",
        "isInternetReachable",
        Boolean,
        "isInternetReachable",
    ),
    (
        "exploitable",
        "isLikelyExploitable",
        Boolean,
        "isLikelyExploitable",
    ),
];

const SYNTHETIC: Shape = Shape {
    source: "/findings/*",
    fields: &[
        ("disposition", "disposition", Text, "disposition"),
        (
            "reachable",
            "internetReachable",
            Boolean,
            "internetReachable",
        ),
        (
            "exploitable",
            "likelyExploitable",
            Boolean,
            "likelyExploitable",
        ),
        ("rating", "impactRating", Number, "impactRating"),
        ("overdue", "overdue", Boolean, "overdue"),
        ("found_by", "detectionSource", Text, "detectionSource"),
        ("detected", "detectedDate", Date, "detectedMonth"),
        ("due", "dueDate", Date, "dueMonth"),
    ],
};

const CSV: Shape = Shape {
    source: "/rows/*",
    fields: &[
        ("disposition", "Disposition", Text, "disposition"),
        (
            "reachable",
            "Internet Reachable",
            Boolean,
            "internetReachable",
        ),
        (
            "exploitable",
            "Likely Exploitable",
            Boolean,
            "likelyExploitable",
        ),
        ("rating", "Impact Rating", Number, "impactRating"),
        ("overdue", "Overdue", Boolean, "overdue"),
        ("found_by", "Detection Source", Text, "detectionSource"),
        ("detected", "Detected Date", Date, "detectedMonth"),
        ("due", "Due Date", Date, "dueMonth"),
    ],
};

fn condition(value: Value) -> Condition {
    Condition::parse(&value, "").unwrap()
}

fn definition(shape: &Shape, csv: bool) -> Definition {
    let words = |list: &[&str]| list.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    let fields = shape.fields.iter().map(|(id, from, kind, _)| Field {
        id: (*id).to_owned(),
        origin: if csv {
            Origin::Column((*from).to_owned())
        } else {
            Origin::Path(FPath::parse(from).unwrap())
        },
        kind: *kind,
        date_formats: words(&["MM/DD/YYYY"]),
        yes: words(&["Yes", "Y"]),
        no: words(&["No", "N"]),
    });
    let class = |reachable: bool, exploitable: bool| {
        condition(json!({"all": [
            {"field": "reachable", "equals": reachable},
            {"field": "exploitable", "equals": exploitable},
        ]}))
    };
    Definition {
        source: FPath::parse(shape.source).unwrap(),
        fields: fields.collect(),
        derived: vec![Derived {
            id: "exposure".into(),
            rules: vec![
                (class(true, true), "IRV+LEV".into()),
                (class(true, false), "IRV+NLEV".into()),
                (class(false, true), "NIRV+LEV".into()),
                (class(false, false), "NIRV+NLEV".into()),
            ],
            otherwise: None,
        }],
    }
}

fn table(file: &str, definition: &Definition) -> Table {
    let path = fixtures().join(file);
    // One report has two title lines above its headings.
    let options = Options {
        header_row: file.contains("brightwater").then_some(3),
        ..Options::default()
    };
    let document =
        Document::open_table(&path, &options, &Limits::default(), &mut |_| Flow::Continue)
            .unwrap()
            .unwrap();
    Table::build(&document, definition, 0, &mut |_| Flow::Continue)
        .unwrap()
        .unwrap()
}

/// Compare one field, grouped, with the counts for it.
fn compare(table: &Table, field: &str, bucket: Option<Bucket>, expected: &Value, note: &str) {
    let by = Grouping {
        field: field.to_owned(),
        bucket,
        order: Vec::new(),
    };
    let every = vec![true; table.len()];
    let groups = table.groups(&every, &by, None, &Measure::Count).unwrap();
    let mut counts = serde_json::Map::new();
    let mut missing = 0;
    for group in &groups {
        let mask = table.select(&group.condition).unwrap();
        let opened = mask.iter().filter(|m| **m).count();
        assert_eq!(opened, group.rows, "{note} {field} {}: rows", group.value);
        // What the window sends back must select the same rows.
        let again = condition(group.condition.to_json());
        assert_eq!(table.select(&again).unwrap(), mask, "{note} {field}");
        match group.kind {
            GroupKind::Value => {
                counts.insert(group.value.clone(), json!(group.rows));
            }
            GroupKind::NotStated => missing = group.rows,
            GroupKind::Unreadable => panic!("{note} {field}: unreadable values"),
            GroupKind::Other => panic!("{note} {field}: values put together"),
        }
    }
    let by_value = expected["byValue"].as_object().unwrap();
    assert_eq!(&counts, by_value, "{note} {field}");
    assert_eq!(
        json!(missing),
        expected["missing"],
        "{note} {field}: missing"
    );
    assert_eq!(groups.iter().map(|g| g.rows).sum::<usize>(), table.len());
}

fn expected(name: &str) -> Value {
    let path = fixtures().join("expected").join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn check(file: &str, shape: &Shape, total: &Value, counts: &Value, note: &str) {
    let table = table(file, &definition(shape, file.ends_with(".csv")));
    assert_eq!(json!(table.len()), *total, "{note}");
    for (id, _, kind, name) in shape.fields {
        let bucket = (*kind == Date).then_some(Bucket::Month);
        compare(&table, id, bucket, &counts[name], note);
    }
    compare(&table, "exposure", None, &counts["exposureClass"], note);
}

#[test]
fn vulnerability_reports_in_json_and_csv() {
    let mut checked = 0;
    for entry in std::fs::read_dir(fixtures().join("expected")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if name.starts_with("format-") {
            continue;
        }
        let expected = expected(&name);
        let file = expected["source"].as_str().unwrap();
        let shape = if file.ends_with(".csv") {
            &CSV
        } else {
            &SYNTHETIC
        };
        check(
            file,
            shape,
            &expected["totalRecords"],
            &expected["fields"],
            &name,
        );
        checked += 1;
    }
    assert_eq!(checked, 6);
}

#[test]
fn published_vulnerability_formats() {
    for (format, source, total, counts) in [
        (
            "vulnerability-detail-report",
            "/vulnerabilities/*",
            "totalRecords",
            "fields",
        ),
        (
            "accepted-vulnerability-info",
            "/acceptedVulnerabilities/*/vulnerabilityDetail",
            "totalRecords",
            "fields",
        ),
        (
            "historical-ver-activity",
            "/activeVulnerabilities/*",
            "totalActiveRecords",
            "activeFields",
        ),
        (
            "historical-ver-activity",
            "/acceptedVulnerabilities/*/vulnerabilityDetail",
            "totalAcceptedRecords",
            "acceptedFields",
        ),
    ] {
        let expected = expected(&format!("format-{format}.json"));
        let shape = Shape {
            source,
            fields: PROGRAM,
        };
        let file = expected["source"].as_str().unwrap();
        check(file, &shape, &expected[total], &expected[counts], source);
    }
}
