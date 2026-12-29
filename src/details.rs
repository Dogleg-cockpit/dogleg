//! What an item is and what it does, for the details in Items and Crafting. The
//! table comes from the installed game through scripts/details.mjs.
use axum::{
    Json,
    extract::Query,
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::Deserialize;
use crate::fixed::Fixed;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet, HashMap}, sync::LazyLock};

static TABLE: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(crate::tables::DETAILS).expect("valid details.json"));
/// What the laptop needs of it. The classes stay here.
static SHOWN: LazyLock<Fixed> = LazyLock::new(|| {
    let mut table = TABLE.clone();
    for part in ["about", "makes", "classes"] {
        table.as_object_mut().map(|t| t.remove(part));
    }
    Fixed::of(&table)
});
/// Only what goes on a ship, for the lists the iPad shares, which should not
/// have to hold it all. A sight or a barrel has a size too, and takes up room.
static PARTS: LazyLock<Fixed> = LazyLock::new(|| {
    let mut at = BTreeMap::new();
    let mut sheets = Vec::new();
    for (n, sheet) in TABLE["sheets"].as_array().into_iter().flatten().enumerate() {
        let facts = sheet["facts"].as_array().map(Vec::as_slice).unwrap_or_default();
        let sized = sheet["size"].as_str().is_some_and(|s| s.starts_with('S'));
        if !sized || facts.iter().any(|f| f["label"] == "Takes up") {
            continue;
        }
        let facts: Vec<_> = facts
            .iter()
            .filter(|f| !matches!(f["label"].as_str(), Some("Size" | "Manufacturer" | "Weight")))
            .map(|f| json!({"label": f["label"], "value": f["value"]}))
            .collect();
        at.insert(n as u64, sheets.len());
        sheets.push(json!({"is": sheet["is"], "size": sheet["size"], "facts": facts}));
    }
    let few = |part: &str| -> BTreeMap<&str, usize> {
        let all = TABLE[part].as_object().into_iter().flatten();
        all.filter_map(|(k, v)| Some((k.as_str(), *at.get(&v.as_u64()?)?))).collect()
    };
    Fixed::of(&json!({"sheets": sheets, "crafted": few("crafted"), "names": few("names")}))
});
static SEVERAL: LazyLock<BTreeSet<&str>> =
    LazyLock::new(|| TABLE["several"].as_array().into_iter().flatten().filter_map(Value::as_str).collect());

/// Letters and digits only, without the `[E-S1]` marks a language pack adds.
fn plain(name: &str) -> String {
    let mut depth = 0;
    name.chars()
        .filter(|c| {
            depth += i32::from(*c == '[');
            let keep = depth == 0;
            depth -= i32::from(*c == ']' && depth > 0);
            keep && c.is_alphanumeric()
        })
        .flat_map(char::to_lowercase)
        .collect()
}
#[derive(Deserialize)]
pub struct Ask {
    /// The blueprint that makes it. It names the item for certain.
    id: Option<String>,
    name: Option<String>,
}
/// The plain name of an item, by its class in the game files.
pub fn named(class: &str) -> Option<&'static str> {
    static NAMES: LazyLock<HashMap<String, &str>> = LazyLock::new(|| {
        let all = TABLE["classes"].as_object().into_iter().flatten();
        all.filter_map(|(name, class)| Some((class.as_str()?.to_lowercase(), name.as_str()))).collect()
    });
    NAMES.get(&class.to_lowercase()).copied()
}
/// The class of the item in the game files, which its picture is named by.
pub fn class(ask: &Ask) -> Option<&'static str> {
    if let Some((id, _)) = ask.id.as_ref().and_then(|id| TABLE["crafted"].as_object()?.get_key_value(id)) {
        return Some(TABLE["makes"][id].as_str().unwrap_or(id));
    }
    TABLE["classes"][plain(ask.name.as_deref()?)].as_str()
}
fn find(ask: &Ask) -> Option<Value> {
    let made = ask.id.as_ref().and_then(|id| TABLE["crafted"][id].as_u64());
    let word = ask.name.as_deref().map(plain).unwrap_or_default();
    let at = made.or_else(|| TABLE["names"][&word].as_u64())?;
    let mut sheet = TABLE["sheets"].get(usize::try_from(at).ok()?)?.clone();
    // Only the name was known, and several items carry it.
    if made.is_none() && SEVERAL.contains(word.as_str()) {
        sheet["several"] = true.into();
    }
    Some(json!({"version": TABLE["version"], "sheet": sheet}))
}
/// One item, for the iPad, which should not have to hold them all.
pub async fn get(Query(ask): Query<Ask>) -> Result<Json<Value>, StatusCode> {
    find(&ask).map(Json).ok_or(StatusCode::NOT_FOUND)
}
/// All of it, for the columns and filters on the laptop.
pub async fn table(asked: HeaderMap) -> Response {
    SHOWN.answer(&asked)
}
/// The ship parts alone, for `public/parts.js`.
pub async fn parts(asked: HeaderMap) -> Response {
    PARTS.answer(&asked)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(id: Option<&str>, name: Option<&str>) -> Option<Value> {
        find(&Ask { id: id.map(Into::into), name: name.map(Into::into) })
    }
    fn fact(found: &Value, label: &str) -> String {
        found["sheet"]["facts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["label"] == label)
            .map_or("none", |f| f["value"].as_str().unwrap())
            .into()
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn parts_are_for_ships() {
        let parts: Value = serde_json::from_slice(PARTS.text()).unwrap();
        let of = |name: &str| parts["names"][name].as_u64().map(|n| parts["sheets"][n as usize].clone());
        let polar = of("polar").unwrap();
        assert_eq!((polar["is"].as_str(), polar["size"].as_str()), (Some("Cooler"), Some("S1")));
        assert!(of("s38pistol").is_none());
        assert!(PARTS.text().len() < 600_000, "{}", PARTS.text().len());
    }
    #[test]
    fn table_fits_the_blueprints() {
        assert_eq!(&TABLE["version"], crate::blueprints::version(), "run scripts/details.mjs");
        let sheets = TABLE["sheets"].as_array().unwrap();
        for (_, at) in TABLE["names"].as_object().unwrap().iter().chain(TABLE["crafted"].as_object().unwrap()) {
            assert!(!sheets[at.as_u64().unwrap() as usize]["facts"].as_array().unwrap().is_empty());
        }
        // Every weapon and piece of armor that can be made says what was asked for.
        for item in crate::blueprints::items() {
            let kind = item["kind"].as_str().unwrap();
            let Some(found) = ask(item["id"].as_str(), None) else {
                assert_eq!(kind, "Other", "{item}");
                continue;
            };
            if kind == "Armor" {
                let pack = found["sheet"]["is"].as_str().unwrap().ends_with("ackpack");
                assert_ne!(fact(&found, if pack { "Storage" } else { "Takes off damage" }), "none", "{item}");
            }
            if kind == "Ship weapons" {
                assert!(found["sheet"]["size"].is_string(), "{item}");
            }
        }
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn class_for_a_picture() {
        let class = |id: Option<&str>, name: Option<&str>| {
            super::class(&Ask { id: id.map(Into::into), name: name.map(Into::into) })
        };
        assert_eq!(class(None, Some("P4-AR Rifle")), Some("behr_rifle_ballistic_01"));
        assert_eq!(class(Some("behr_rifle_ballistic_01"), None), Some("behr_rifle_ballistic_01"));
        assert_eq!(class(Some("../secret"), None), None);
        assert_eq!(class(Some("../secret"), Some("../secret")), None);
        // Each one is safe as the name of a file.
        for all in ["classes", "makes"] {
            for class in TABLE[all].as_object().unwrap().values() {
                let safe = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
                assert!(class.as_str().unwrap().bytes().all(safe), "{class}");
            }
        }
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn found_by_name() {
        let rifle = ask(None, Some("P4-AR Rifle")).unwrap();
        // The game's own description says 550, and its records 810.
        assert_eq!(fact(&rifle, "Automatic"), "810 a minute");
        assert_eq!(fact(&rifle, "Damage a second"), "162");
        assert_eq!(fact(&rifle, "Effective range"), "50 m");
        assert_eq!(ask(None, Some("[P-S1] p4 ar rifle")), Some(rifle));
        assert!(ask(None, Some("no such thing")).is_none());
        assert!(ask(None, None).is_none());
    }
}
