//! Masks inside JSON, by path.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Number, Value as Json};

use crate::collation::Collation;
use crate::decision::Mask;
use crate::detect::{self, Finding};
use crate::mask::{Masker, Use};
use crate::secret::Scope;
use crate::shape::Shape;
use crate::value::Value;

const LONGEST_KEY: usize = 40;
const MOST_DIGITS_IN_KEY: usize = 3;
pub(crate) const ROOT: &str = "$";

/// What happens to the values at one path.
pub(crate) enum Leaf {
    Keep(Vec<Finding>),
    Mask(Box<Masker>),
}

/// Whether a key is a name that a developer gave, and not itself a value.
pub(crate) fn is_plain_key(key: &str) -> bool {
    let is_name = |character: char| character.is_ascii_alphanumeric() || "_-".contains(character);
    let digits = key.bytes().filter(u8::is_ascii_digit).count();
    (1..=LONGEST_KEY).contains(&key.len())
        && key.chars().all(is_name)
        && !key.starts_with(|character: char| character.is_ascii_digit() || character == '-')
        && digits <= MOST_DIGITS_IN_KEY
}

/// The path of a key below another path, as the server writes paths.
fn below(path: &str, key: &str) -> String {
    let is_word = key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if is_word && !key.is_empty() {
        format!("{path}.{key}")
    } else {
        format!("{path}.{}", Json::from(key))
    }
}

/// Whether all keys of a path are names.
fn is_plain_path(path: &str) -> bool {
    path.split('.')
        .skip(1)
        .all(|part| is_plain_key(part.trim_end_matches("[*]")))
}

fn is_empty(json: &Json) -> bool {
    match json {
        Json::Array(items) => items.is_empty(),
        Json::Object(entries) => entries.is_empty(),
        _ => false,
    }
}

/// Calls a function for every value and for every empty list or object, with
/// its path and whether that holds names only.
pub(crate) fn visit(json: &Json, found: &mut impl FnMut(&str, &Json, bool)) {
    visit_below(json, ROOT, true, found);
}

fn visit_below(json: &Json, path: &str, is_plain: bool, found: &mut impl FnMut(&str, &Json, bool)) {
    match json {
        _ if is_empty(json) => {
            if path != ROOT {
                found(path, json, is_plain);
            }
        }
        Json::Array(items) => {
            let path = format!("{path}[*]");
            for item in items {
                visit_below(item, &path, is_plain, found);
            }
        }
        Json::Object(entries) => {
            for (key, value) in entries {
                let is_plain = is_plain && is_plain_key(key);
                visit_below(value, &below(path, key), is_plain, found);
            }
        }
        _ => found(path, json, is_plain),
    }
}

/// Masks the values at known paths. The error says what stops it.
pub(crate) fn mask_paths(
    text: &[u8],
    leaves: &mut BTreeMap<String, Leaf>,
    seen: &mut BTreeSet<Finding>,
) -> Result<Vec<u8>, String> {
    let json: Json = serde_json::from_slice(text).map_err(|_| "is not JSON".to_owned())?;
    let json = walk(json, ROOT, &mut |path, value| {
        if is_empty(&value) && leads_to_leaf(leaves, path) {
            return Ok(value);
        }
        let Some(leaf) = leaves.get_mut(path) else {
            return Err(if is_plain_path(path) {
                format!("has the path {path}, on which the plan does not decide")
            } else {
                "has a path on which the plan does not decide, with a key that is no name"
                    .to_owned()
            });
        };
        match leaf {
            Leaf::Keep(accepted) => {
                let text = match &value {
                    Json::String(text) => text.clone(),
                    other => other.to_string(),
                };
                let found = detect::scan(text.as_bytes());
                seen.extend(found.iter().filter(|finding| !accepted.contains(finding)));
                Ok(value)
            }
            Leaf::Mask(masker) => mask_leaf(value, masker),
        }
    })?;
    serde_json::to_vec(&json).map_err(|_| "is not JSON".to_owned())
}

/// Whether the plan decides on something below a path.
fn leads_to_leaf(leaves: &BTreeMap<String, Leaf>, path: &str) -> bool {
    leaves.keys().any(|known| {
        known
            .strip_prefix(path)
            .is_some_and(|rest| rest.starts_with(['.', '[']))
    })
}

/// Masks every value. Keys stay when they look like names.
pub(crate) fn mask_all(text: &[u8], scope: &Scope) -> Option<Vec<u8>> {
    let json: Json = serde_json::from_slice(text).ok()?;
    let mut masker = leaf_masker(Mask::Text, scope.clone());
    let mut keys = leaf_masker(Mask::Code, scope.clone());
    let json = rename_keys(json, &mut keys);
    let json = walk(json, ROOT, &mut |_, value| mask_leaf(value, &mut masker)).ok()?;
    serde_json::to_vec(&json).ok()
}

pub(crate) fn leaf_masker(mask: Mask, scope: Scope) -> Masker {
    Masker::new(
        mask,
        Shape::Text(u64::MAX),
        scope,
        Collation::new(""),
        Use {
            is_distinct: false,
            is_linked: false,
        },
    )
}

fn rename_keys(json: Json, keys: &mut Masker) -> Json {
    match json {
        Json::Array(items) => items
            .into_iter()
            .map(|item| rename_keys(item, keys))
            .collect(),
        Json::Object(entries) => Json::Object(
            entries
                .into_iter()
                .map(|(key, value)| {
                    let key = if is_plain_key(&key) {
                        key
                    } else {
                        keys.text(key.as_bytes()).unwrap_or_default()
                    };
                    (key, rename_keys(value, keys))
                })
                .collect(),
        ),
        other => other,
    }
}

type Change<'a> = dyn FnMut(&str, Json) -> Result<Json, String> + 'a;

fn walk(json: Json, path: &str, change: &mut Change) -> Result<Json, String> {
    match json {
        empty if is_empty(&empty) && path == ROOT => Ok(empty),
        empty if is_empty(&empty) => change(path, empty),
        Json::Array(items) => {
            let path = format!("{path}[*]");
            items
                .into_iter()
                .map(|item| walk(item, &path, change))
                .collect()
        }
        Json::Object(entries) => {
            let mut changed = Map::with_capacity(entries.len());
            for (key, value) in entries {
                let value = walk(value, &below(path, &key), change)?;
                changed.insert(key, value);
            }
            Ok(Json::Object(changed))
        }
        leaf => change(path, leaf),
    }
}

fn mask_leaf(json: Json, masker: &mut Masker) -> Result<Json, String> {
    let blank = matches!(masker.mask, Mask::Null | Mask::Empty);
    Ok(match json {
        Json::Null => Json::Null,
        _ if masker.mask == Mask::Null => Json::Null,
        Json::Bool(_) if blank => Json::Bool(false),
        Json::Bool(_) => Json::Bool(masker.flip()),
        Json::Number(_) if blank => Json::from(0),
        Json::Number(number) => {
            let text = number.to_string();
            let moved: Number = masker
                .number(&text)?
                .parse()
                .map_err(|_| "has a number that is not JSON")?;
            Json::Number(moved)
        }
        Json::String(text) => match masker.apply(&Value::text(text))? {
            Value::Text(text) => Json::String(String::from_utf8_lossy(&text).into_owned()),
            _ => Json::Null,
        },
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Key;

    fn mask(text: &str, plan: &[(&str, Option<Mask>)]) -> Result<(String, usize), String> {
        let key = Key::derived_from(b"a secret of a test");
        let mut leaves = plan
            .iter()
            .map(|(path, mask)| {
                let leaf = mask.map_or(Leaf::Keep(vec![]), |mask| {
                    Leaf::Mask(Box::new(leaf_masker(mask, key.scope(path))))
                });
                ((*path).to_owned(), leaf)
            })
            .collect();
        let mut seen = BTreeSet::new();
        let out = mask_paths(text.as_bytes(), &mut leaves, &mut seen)?;
        Ok((String::from_utf8_lossy(&out).into_owned(), seen.len()))
    }

    #[test]
    fn masks_by_path_and_keeps_the_structure() {
        let (out, seen) = mask(
            r#"{"b":{"mail":"jan@corp.nl"},"a":[{"n":120.50},{"n":-7}],"on":true,"e":[],"z":null}"#,
            &[
                ("$.b.mail", Some(Mask::Email)),
                ("$.a[*].n", Some(Mask::Number)),
                ("$.on", None),
                ("$.e[*]", None),
                ("$.z", Some(Mask::Text)),
            ],
        )
        .unwrap();
        let json: Json = serde_json::from_str(&out).unwrap();
        assert!(
            json["b"]["mail"]
                .as_str()
                .unwrap()
                .ends_with("@example.com")
        );
        assert_eq!(json["a"][0]["n"].to_string().len(), 6);
        assert!(json["a"][1]["n"].as_i64().unwrap() < 0);
        assert!(!out.contains("120.50") && out.contains(r#""on":true,"e":[],"z":null"#));
        assert_eq!(seen, 0);
        assert_eq!(mask(r#"{"a":"x@corp.nl"}"#, &[("$.a", None)]).unwrap().1, 1);
    }

    #[test]
    fn stops_at_a_path_without_a_decision() {
        let plan = [("$.a", None)];
        assert!(mask(r#"{"a":1,"b":2}"#, &plan).unwrap_err().contains("$.b"));
        assert!(mask(r#"{"b":{}}"#, &plan).unwrap_err().contains("$.b"));
        let hidden = mask(r#"{"jan@corp.nl":2}"#, &plan).unwrap_err();
        assert!(!hidden.contains("jan"), "{hidden}");
        assert!(mask("{", &plan).is_err());
        assert_eq!(mask("{}", &plan).unwrap().0, "{}");
    }

    #[test]
    fn masks_everything_but_names_of_keys() {
        let scope = Key::derived_from(b"a secret of a test").scope("all");
        let text =
            r#"{"name":"Jan","tel. 0612345678":["Piet",12345,true,{}],"x":{"jan@corp.nl":[]}}"#;
        let out = String::from_utf8(mask_all(text.as_bytes(), &scope).unwrap()).unwrap();
        for real in ["Jan", "Piet", "12345", "0612345678", "corp"] {
            assert!(!out.contains(real), "{out}");
        }
        assert!(out.contains("\"name\":"));
        assert!(mask_all(b"x", &scope).is_none());
    }
}
