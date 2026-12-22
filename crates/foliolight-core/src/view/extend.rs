// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Building one view on another. This works on the files as written, and the
//! result is then read and checked like any other view.

use crate::condition::Mistake;
use serde_json::{Map, Value};

/// The most sections inside sections that are looked through.
const DEPTH: usize = 8;

type Object = Map<String, Value>;

fn id(value: &Value) -> Option<&str> {
    value.get("id").and_then(Value::as_str)
}

fn list(object: &Object, name: &str) -> Vec<Value> {
    let found = object.get(name).and_then(Value::as_array);
    found.cloned().unwrap_or_default()
}

/// Give the list that holds a section, and where in it the section is.
fn holder<'v>(
    sections: &'v mut Vec<Value>,
    wanted: &str,
    depth: usize,
) -> Option<(&'v mut Vec<Value>, usize)> {
    if let Some(at) = sections.iter().position(|s| id(s) == Some(wanted)) {
        return Some((sections, at));
    }
    if depth == 0 {
        return None;
    }
    sections.iter_mut().find_map(|s| {
        let inner = s.get_mut("sections")?.as_array_mut()?;
        holder(inner, wanted, depth - 1)
    })
}

/// Every list of sections: one for each page, or the view's own.
fn places(result: &mut Object) -> Vec<&mut Vec<Value>> {
    if result.contains_key("pages") {
        let pages = result.get_mut("pages").and_then(Value::as_array_mut);
        return pages
            .into_iter()
            .flatten()
            .filter_map(|p| p.get_mut("sections")?.as_array_mut())
            .collect();
    }
    let own = result
        .entry("sections")
        .or_insert_with(|| Value::Array(Vec::new()));
    own.as_array_mut().into_iter().collect()
}

fn put_section(result: &mut Object, mut section: Value, at: &str) -> Result<(), Mistake> {
    let fail = |message: &str| {
        Err(Mistake {
            at: at.to_owned(),
            message: message.to_owned(),
        })
    };
    let Some(own) = id(&section).map(str::to_owned) else {
        return fail("Each section needs an id.");
    };
    let mut take = |name: &str| -> Option<String> {
        let taken = section.as_object_mut()?.shift_remove(name)?;
        taken.as_str().map(str::to_owned)
    };
    let (before, after) = (take("before"), take("after"));
    let remove = section.get("remove") == Some(&Value::Bool(true));
    let mut places = places(result);
    for list in &mut places {
        if let Some((list, i)) = holder(list, &own, DEPTH) {
            if remove {
                list.remove(i);
                return Ok(());
            }
            if before.is_none() && after.is_none() {
                list[i] = section;
                return Ok(());
            }
            list.remove(i);
            break;
        }
    }
    if remove {
        return fail("The other view has no section with this id to remove.");
    }
    if let Some(near) = before.as_deref().or(after.as_deref()) {
        for list in &mut places {
            if let Some((list, i)) = holder(list, near, DEPTH) {
                list.insert(i + usize::from(before.is_none()), section);
                return Ok(());
            }
        }
        return fail("The other view has no section with the id to place this by.");
    }
    match places.last_mut() {
        Some(list) => list.push(section),
        None => return fail("The other view has no page to add this to."),
    }
    Ok(())
}

/// Replace the entries of a list that have the same id, and add the others.
fn put_all(result: &mut Object, name: &str, new: Vec<Value>) {
    if new.is_empty() {
        return;
    }
    let mut all = list(result, name);
    for item in new {
        match all
            .iter()
            .position(|o| id(o).is_some() && id(o) == id(&item))
        {
            Some(i) => all[i] = item,
            None => all.push(item),
        }
    }
    result.insert(name.to_owned(), Value::Array(all));
}

/// Apply a view to the one it extends. There is one level only.
pub fn extend(base: &Value, over: &Value) -> Result<Value, Mistake> {
    let fail = |at: &str, message: &str| Mistake {
        at: at.to_owned(),
        message: message.to_owned(),
    };
    let (Some(base), Some(over)) = (base.as_object(), over.as_object()) else {
        return Err(fail("", "A view is a set of named fields."));
    };
    if base.contains_key("extends") {
        let message = "The other view builds on a third one. Only one level is possible.";
        return Err(fail("/extends", message));
    }
    let mut result = base.clone();
    let new_datasets = list(over, "datasets");
    if !new_datasets.is_empty() {
        // The paths in these were for the other view's records.
        result.shift_remove("fit");
    }
    for (name, value) in over {
        match name.as_str() {
            "extends" | "datasets" | "sections" | "pages" => {}
            "hidden" => {
                let mut all = list(&result, "hidden");
                all.extend(list(over, "hidden"));
                result.insert(name.clone(), Value::Array(all));
            }
            _ => {
                result.insert(name.clone(), value.clone());
            }
        }
    }
    put_all(&mut result, "datasets", new_datasets);
    put_all(&mut result, "pages", list(over, "pages"));
    for (i, section) in list(over, "sections").into_iter().enumerate() {
        put_section(&mut result, section, &format!("/sections/{i}"))?;
    }
    Ok(Value::Object(result))
}
