// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The opposite of `extend`: what a changed copy of a view has to say so that
//! it can build on the original and get its later improvements.

use super::extend::extend;
use serde_json::{Map, Value, json};

type Object = Map<String, Value>;

fn id(value: &Value) -> &str {
    value["id"].as_str().unwrap_or_default()
}

fn list<'v>(object: &'v Object, name: &str) -> &'v [Value] {
    let found = object.get(name).and_then(Value::as_array);
    found.map_or(&[], Vec::as_slice)
}

fn by_id<'v>(items: &'v [Value], wanted: &str) -> Option<&'v Value> {
    items.iter().find(|i| id(i) == wanted)
}

/// Entries that are new or changed.
fn changed(base: &[Value], edited: &[Value]) -> Vec<Value> {
    let is_same = |item: &&Value| by_id(base, id(item)) != Some(item);
    edited.iter().filter(is_same).cloned().collect()
}

/// Changes to one list of sections.
fn sections(base: &[Value], edited: &[Value], out: &mut Vec<Value>) {
    for old in base {
        if by_id(edited, id(old)).is_none() {
            out.push(json!({"id": id(old), "remove": true}));
        }
    }
    // What the list looks like after the changes so far.
    let mut now: Vec<&str> = base.iter().map(id).collect();
    now.retain(|i| by_id(edited, i).is_some());
    for (at, section) in edited.iter().enumerate() {
        let own = id(section);
        let in_place = now.get(at) == Some(&own);
        if in_place && by_id(base, own) == Some(section) {
            continue;
        }
        let mut section = section.clone();
        if !in_place {
            let near = match at.checked_sub(1) {
                Some(before) => Some(("after", id(&edited[before]))),
                None => now.first().map(|first| ("before", *first)),
            };
            if let (Some((word, near)), Some(section)) = (near, section.as_object_mut()) {
                section.insert(word.to_owned(), json!(near));
            }
            now.retain(|i| *i != own);
            now.insert(at.min(now.len()), own);
        }
        out.push(section);
    }
}

/// A view that builds on `base` and comes out as `edited`. Some changes cannot
/// be said that way, and then there is none.
pub fn overlay(base: &Value, edited: &Value) -> Option<Value> {
    let (old, new) = (base.as_object()?, edited.as_object()?);
    let mut result = Object::new();
    let datasets = changed(list(old, "datasets"), list(new, "datasets"));
    for (name, value) in new {
        let is_same = old.get(name) == Some(value);
        match name.as_str() {
            "datasets" | "sections" | "pages" => {}
            "apiVersion" | "kind" | "metadata" => {
                result.insert(name.clone(), value.clone());
            }
            // Changed datasets make the other view's rules void.
            "fit" if !datasets.is_empty() => {
                result.insert(name.clone(), value.clone());
            }
            "hidden" if !is_same => {
                let more = list(new, "hidden").strip_prefix(list(old, "hidden"))?;
                result.insert(name.clone(), json!(more));
            }
            _ if is_same => {}
            _ => {
                result.insert(name.clone(), value.clone());
            }
        }
        if name == "metadata" {
            let about = &base["metadata"];
            let version = about["version"].as_str().unwrap_or_default();
            // Later versions that keep to the same shape are fine.
            let extends = format!("{}@^{version}", id(about));
            result.insert("extends".to_owned(), json!(extends));
        }
    }
    if !datasets.is_empty() {
        result.insert("datasets".to_owned(), json!(datasets));
    }
    let mut pages = Vec::new();
    let mut parts = Vec::new();
    for page in list(new, "pages") {
        let before = by_id(list(old, "pages"), id(page));
        let mut others = page.clone();
        if let (Some(before), Some(page)) = (before, others.as_object_mut()) {
            page.insert("sections".to_owned(), before["sections"].clone());
        }
        let (Some(before), Some(page)) = (before.and_then(Value::as_object), page.as_object())
        else {
            pages.push(page.clone());
            continue;
        };
        if others.as_object() == Some(before) {
            sections(list(before, "sections"), list(page, "sections"), &mut parts);
        } else {
            pages.push(Value::Object(page.clone()));
        }
    }
    sections(list(old, "sections"), list(new, "sections"), &mut parts);
    if !pages.is_empty() {
        result.insert("pages".to_owned(), json!(pages));
    }
    if !parts.is_empty() {
        result.insert("sections".to_owned(), json!(parts));
    }
    let result = Value::Object(result);
    // The proof that nothing is lost.
    (extend(base, &result).ok()? == *edited).then_some(result)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn base() -> Value {
        json!({
            "apiVersion": "x", "kind": "ViewSchema",
            "metadata": {"id": "a/b", "version": "1.2.0", "name": "B"},
            "hidden": ["/x"],
            "fit": {"required": []},
            "datasets": [{"id": "d", "source": "/d/*"}, {"id": "e", "source": "/e/*"}],
            "pages": [
                {"id": "one", "label": "One", "sections": [{"id": "s1"}, {"id": "s2"}, {"id": "s3"}]},
                {"id": "two", "sections": [{"id": "t1"}]},
            ],
        })
    }

    fn made(change: impl FnOnce(&mut Value)) -> Option<Value> {
        let mut edited = base();
        edited["metadata"] = json!({"id": "me/b", "version": "1.0.0", "name": "Mine"});
        change(&mut edited);
        let made = overlay(&base(), &edited)?;
        assert_eq!(extend(&base(), &made).unwrap(), edited);
        assert_eq!(made["extends"], "a/b@^1.2.0");
        Some(made)
    }

    #[test]
    fn only_what_changed_is_said() {
        let same = made(|_| {}).unwrap();
        assert_eq!(same.as_object().unwrap().len(), 4);
        let one = made(|v| v["pages"][0]["sections"][1]["label"] = json!("New")).unwrap();
        assert_eq!(one["sections"], json!([{"id": "s2", "label": "New"}]));
        assert!(one.get("pages").is_none());
        let data = made(|v| v["datasets"][1]["label"] = json!("E")).unwrap();
        assert_eq!(data["datasets"].as_array().unwrap().len(), 1);
        assert_eq!(data["fit"], json!({"required": []}));
        let more = made(|v| v["hidden"] = json!(["/x", "/y"])).unwrap();
        assert_eq!(more["hidden"], json!(["/y"]));
    }

    #[test]
    fn sections_can_move_come_and_go() {
        made(|v| v["pages"][0]["sections"] = json!([{"id": "s3"}, {"id": "s1"}, {"id": "s2"}]))
            .unwrap();
        made(|v| v["pages"][0]["sections"] = json!([{"id": "s3"}, {"id": "s2"}, {"id": "s1"}]))
            .unwrap();
        made(|v| v["pages"][0]["sections"] = json!([{"id": "n"}, {"id": "s2"}, {"id": "m"}]))
            .unwrap();
        made(|v| v["pages"][0]["label"] = json!("First")).unwrap();
        let pages = json!([{"id": "three", "sections": []}]);
        made(|v| {
            v["pages"]
                .as_array_mut()
                .unwrap()
                .extend(pages.as_array().cloned().unwrap())
        })
        .unwrap();
    }

    #[test]
    fn what_cannot_be_said_is_refused() {
        assert_eq!(made(|v| v["hidden"] = json!([])), None);
        assert_eq!(made(|v| v["datasets"] = json!([])), None);
        assert_eq!(made(|v| v["pages"].as_array_mut().unwrap().reverse()), None);
        assert_eq!(
            made(|v| drop(v.as_object_mut().unwrap().remove("fit"))),
            None
        );
    }
}
