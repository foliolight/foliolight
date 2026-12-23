// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::Limits;
use crate::document::{Format, from_text};
use serde_json::{Value, json};

const TODAY: &str = "2026-12-22T15:00:00Z";

fn table(text: &str, fields: &[(&str, FieldType)]) -> Table {
    let document = from_text(text, Format::Json, &Limits::default()).unwrap();
    let definition = Definition {
        source: FPath::parse("/*").unwrap(),
        fields: fields
            .iter()
            .map(|(id, kind)| Field {
                id: (*id).to_owned(),
                origin: Origin::Path(FPath::parse(id).unwrap()),
                kind: *kind,
                date_formats: vec!["M/D/YYYY".into()],
                yes: vec!["Y".into()],
                no: vec!["N".into()],
            })
            .collect(),
        derived: Vec::new(),
    };
    let today = parse_iso(TODAY).unwrap();
    Table::build(&document, &definition, today, &mut |_| Flow::Continue)
        .unwrap()
        .unwrap()
}

fn fits(table: &Table, condition: Value) -> Vec<usize> {
    let condition = Condition::parse(&condition, "").unwrap();
    let mask = table.select(&condition).unwrap();
    (0..mask.len()).filter(|i| mask[*i]).collect()
}

#[test]
fn nothing_is_guessed_or_dropped() {
    let text = r#"[{"n": 5}, {"n": "5.0"}, {"n": null}, {}, {"n": ""}, {"n": []}, {"n": "high"}, {"n": [1, 2]}, {"n": 0}]"#;
    let table = table(text, &[("n", FieldType::Number)]);
    let by = Grouping {
        field: "n".into(),
        bucket: None,
        order: vec!["9".into(), "5".into()],
    };
    let groups = table
        .groups(&vec![true; 9], &by, None, &Measure::Count)
        .unwrap();
    let seen: Vec<_> = groups
        .iter()
        .map(|g| (g.kind, g.value.as_str(), g.rows))
        .collect();
    use GroupKind::{NotStated, Unreadable, Value};
    assert_eq!(
        seen,
        [
            (Value, "9", 0),
            (Value, "5", 2),
            (Value, "0", 1),
            (Unreadable, "", 2),
            (NotStated, "", 4),
        ]
    );
    // An average is of the numbers there are, never counting gaps as zero.
    let average = table.measure(&vec![true; 9], &Measure::Average("n".into()));
    assert_eq!(average, Ok(Some(10.0 / 3.0)));
    let none = table.measure(&vec![false; 9], &Measure::Sum("n".into()));
    assert_eq!(none, Ok(None));
}

#[test]
fn opposite_tests_split_every_row() {
    let table = table(r#"[{"s": "a"}, {"s": "b"}, {}]"#, &[("s", FieldType::Text)]);
    assert_eq!(fits(&table, json!({"field": "s", "equals": "a"})), [0]);
    assert_eq!(
        fits(&table, json!({"field": "s", "notEquals": "a"})),
        [1, 2]
    );
    assert_eq!(
        fits(&table, json!({"field": "s", "notIn": ["a", "b"]})),
        [2]
    );
    assert_eq!(fits(&table, json!({"field": "s", "exists": false})), [2]);
    assert_eq!(
        fits(&table, json!({"not": {"field": "s", "contains": "A"}})),
        [1, 2]
    );
    assert!(
        table
            .select(&Condition::parse(&json!({"field": "x", "missing": true}), "").unwrap())
            .is_err()
    );
}

#[test]
fn dates_compare_as_written() {
    let text = r#"[{"d": "2026-12-21"}, {"d": "2026-12-22T23:30:00-05:00"}, {"d": "1/2/2027"}, {"d": "soon"}, {}]"#;
    let table = table(text, &[("d", FieldType::Date)]);
    assert_eq!(fits(&table, json!({"field": "d", "before": "today"})), [0]);
    // Written as the 22nd, though it is already the 23rd in UTC.
    assert_eq!(
        fits(&table, json!({"field": "d", "between": ["today", "today"]})),
        [1]
    );
    assert_eq!(
        fits(&table, json!({"field": "d", "after": "today+10d"})),
        [2]
    );
    assert_eq!(
        fits(&table, json!({"field": "d", "day": "2026-12-22"})),
        [1]
    );
    assert_eq!(
        fits(&table, json!({"field": "d", "month": "2026-12"})),
        [0, 1]
    );
    assert_eq!(fits(&table, json!({"field": "d", "unreadable": true})), [3]);
}

#[test]
fn periods() {
    let day = parse_iso("2026-10-15").unwrap() / DAY;
    let names = [
        Bucket::Day,
        Bucket::Week,
        Bucket::Month,
        Bucket::Quarter,
        Bucket::Year,
    ]
    .map(|b| period(day, b));
    assert_eq!(
        names,
        [
            "2026-10-15",
            "2026-10-12 week",
            "2026-10",
            "2026 Q4",
            "2026"
        ]
    );
}

#[test]
fn sorting_is_natural_and_gaps_stay_last() {
    let text = r#"[{"c": "ac-10"}, {}, {"c": "AC-2"}, {"c": "ac-2.1"}, {"c": "au-1"}]"#;
    let table = table(text, &[("c", FieldType::Text)]);
    let every = vec![true; 5];
    assert_eq!(
        table.rows(&every, &[("c", false)]).unwrap(),
        [2, 3, 0, 4, 1]
    );
    assert_eq!(table.rows(&every, &[("c", true)]).unwrap(), [4, 0, 3, 2, 1]);
    assert_eq!(table.rows(&every, &[]).unwrap(), [0, 1, 2, 3, 4]);
}

#[test]
fn stacked_groups_add_up() {
    let text = r#"[{"a": "x", "b": true}, {"a": "x", "b": "N"}, {"a": "x"}, {"b": "Y"}]"#;
    let table = table(text, &[("a", FieldType::Text), ("b", FieldType::Boolean)]);
    let by = |field: &str| Grouping {
        field: field.into(),
        bucket: None,
        order: Vec::new(),
    };
    let groups = table
        .groups(&vec![true; 4], &by("a"), Some(&by("b")), &Measure::Count)
        .unwrap();
    for group in &groups {
        assert_eq!(
            group.parts.iter().map(|p| p.rows).sum::<usize>(),
            group.rows
        );
    }
    let parts: Vec<_> = groups[0].parts.iter().map(|p| p.value.as_str()).collect();
    assert_eq!(parts, ["true", "false", ""]);
}

#[test]
fn stated_date_formats() {
    let day = |text, format| parse_format(text, format).map(|d| period(d, Bucket::Day));
    assert_eq!(
        day("10/05/2026", "MM/DD/YYYY").as_deref(),
        Some("2026-10-05")
    );
    assert_eq!(day("5.1.2026", "D.M.YYYY").as_deref(), Some("2026-01-05"));
    for (text, format) in [
        ("13/01/2026", "MM/DD/YYYY"),
        ("1/2/2026", "MM/DD/YYYY"),
        ("10/05/26", "MM/DD/YYYY"),
        ("10/05/2026x", "MM/DD/YYYY"),
        ("é", "MM/DD/YYYY"),
    ] {
        assert_eq!(day(text, format), None, "{text}");
    }
}

#[test]
fn mistakes_say_where() {
    let at = |value: Value| Condition::parse(&value, "/filter").unwrap_err().at;
    assert_eq!(at(json!({"all": [{"field": "a"}]})), "/filter/all/0");
    assert_eq!(
        at(json!({"field": "a", "equals": 1, "missing": true})),
        "/filter"
    );
    assert_eq!(at(json!({"field": "a", "near": 1})), "/filter/near");
    assert_eq!(
        at(json!({"field": "a", "before": "today-30"})),
        "/filter/before"
    );
    let mut deep = json!({"field": "a", "missing": true});
    for _ in 0..20 {
        deep = json!({"not": deep});
    }
    assert!(Condition::parse(&deep, "").is_err());
}

#[test]
fn empty_months_show_as_zero() {
    let table = table(
        r#"[{"at": "2026-01-31"}, {"at": "2026-04-01"}, {"at": "2026-04-30"}]"#,
        &[("at", FieldType::Date)],
    );
    let by = Grouping {
        field: "at".into(),
        bucket: Some(Bucket::Month),
        order: vec![],
    };
    let mask = vec![true; table.len()];
    let groups = table.groups(&mask, &by, None, &Measure::Count).unwrap();
    let found: Vec<_> = groups.iter().map(|g| (g.value.as_str(), g.rows)).collect();
    assert_eq!(
        found,
        [
            ("2026-01", 1),
            ("2026-02", 0),
            ("2026-03", 0),
            ("2026-04", 2)
        ]
    );
}

#[test]
fn a_listed_number_takes_in_the_ways_of_writing_it() {
    let table = table(r#"[{"n": 5.0}, {"n": 5}]"#, &[("n", FieldType::Number)]);
    let by = Grouping {
        field: "n".into(),
        bucket: None,
        order: vec!["5".into()],
    };
    let groups = table
        .groups(&vec![true; 2], &by, None, &Measure::Count)
        .unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!((groups[0].value.as_str(), groups[0].rows), ("5", 2));
}

#[test]
fn many_values_of_a_second_field_are_put_together() {
    // Sixty values of b, the low ones used more often.
    let records: Vec<Value> = (0..60)
        .flat_map(|b| (0..=(59 - b) / 20).map(move |_| json!({"a": "x", "b": format!("v{b}")})))
        .chain([json!({"a": "y", "b": "v59"})])
        .collect();
    let rows = records.len();
    let table = table(
        &Value::Array(records).to_string(),
        &[("a", FieldType::Text), ("b", FieldType::Text)],
    );
    let grouping = |field: &str, order: &[&str]| Grouping {
        field: field.into(),
        bucket: None,
        order: order.iter().map(|v| (*v).to_owned()).collect(),
    };
    let all = vec![true; rows];
    let by = grouping("a", &[]);
    let then = grouping("b", &["v59", "absent"]);
    let groups = table
        .groups(&all, &by, Some(&then), &Measure::Count)
        .unwrap();
    for group in &groups {
        let parts = &group.parts;
        assert_eq!(parts.iter().map(|p| p.rows).sum::<usize>(), group.rows);
        let other = parts.iter().find(|p| p.kind == GroupKind::Other);
        if let Some(other) = other {
            // Sixty values in the file, of which 24 are shown.
            assert_eq!(other.value, "36");
            // Its filter opens exactly the rows it counts.
            let both = Condition::All(vec![group.condition.clone(), other.condition.clone()]);
            let chosen = table.select(&both).unwrap();
            assert_eq!(chosen.iter().filter(|c| **c).count(), other.rows);
        }
    }
    assert_eq!(groups[0].parts[0].value, "v59");
    assert_eq!(groups[0].parts[1].value, "absent");
    // 24 shown, the listed one with no records, and the rest together.
    assert_eq!(groups[0].parts.len(), 26);
}
