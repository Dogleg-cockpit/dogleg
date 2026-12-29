//! Readable item names from the game's own English localization file, when
//! the player keeps one in LIVE/data. Read-only, and nothing leaves this PC.
use crate::App;
use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use crate::keep::Mutex;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    sync::{Arc, LazyLock},
    time::{Duration, Instant, SystemTime},
};

pub fn ini() -> std::path::PathBuf {
    crate::game::file("data/Localization/english/global.ini")
}
const PREFIX: &str = "item_name";

type Table = Arc<HashMap<String, String>>;
static CACHE: Mutex<Option<(Instant, Option<SystemTime>, Table)>> = Mutex::new(None);

/// A reported name without its entity number:
/// "GATS_BallisticGatling_S3_1000000007041" becomes "GATS_BallisticGatling_S3".
pub fn class(raw: &str) -> &str {
    match raw.rsplit_once('_') {
        Some((head, id)) if id.len() >= 6 && id.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => raw,
    }
}
fn clean(value: &str) -> Option<String> {
    let mut v = value.trim();
    // Community files put a type and size tag such as "[P-S3]" before the name.
    while let Some(rest) = v.strip_prefix('[') {
        let (tag, tail) = rest.split_once(']')?;
        if tag.len() > 12 {
            break;
        }
        v = tail.trim_start();
    }
    (!v.is_empty()
        && v.len() <= 120
        && !v.starts_with('@')
        && !v.contains("PLACEHOLDER")
        && !v.chars().any(char::is_control))
    .then(|| v.to_owned())
}
fn parse(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim_start_matches('\u{feff}').trim();
        let key = key.split(',').next().unwrap_or(key);
        let Some(id) = key
            .get(..PREFIX.len())
            .filter(|p| p.eq_ignore_ascii_case(PREFIX))
            // Some come as "item_Name_nvs_shoes_01", some without that underscore.
            .map(|_| key[PREFIX.len()..].trim_start_matches('_').to_ascii_lowercase())
        else {
            continue;
        };
        if id.is_empty() || id.ends_with("_short") {
            continue;
        }
        if let Some(name) = clean(value) {
            out.insert(id, name);
        }
    }
    out
}
/// Every item title as the game shows it, with any tag before it.
pub fn titles() -> Vec<String> {
    let Ok(bytes) = fs::read(ini()) else {
        return vec![];
    };
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, value)| {
            let key = key.trim_start_matches('\u{feff}').to_ascii_lowercase();
            key.starts_with("item") && !key.contains("desc") && clean(value).is_some()
        })
        .map(|(_, value)| value.trim().to_owned())
        .collect()
}
/// Items that the log calls otherwise than the name file does, from the game's
/// files: which classes go by the name under each of its keys.
static CLASSES: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| {
    let table: serde_json::Value = serde_json::from_str(crate::tables::CLASSES).expect("valid class table");
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for (class, key) in table["names"].as_object().into_iter().flatten() {
        out.entry(key.as_str().unwrap_or_default().into()).or_default().push(class.clone());
    }
    out
});
/// Add those to the table. A class with a name of its own keeps it.
fn join(text: &str, table: &mut HashMap<String, String>) {
    for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
        let key = key.trim_start_matches('\u{feff}').trim().to_ascii_lowercase();
        if let Some(classes) = CLASSES.get(key.split(',').next().unwrap_or(&key))
            && let Some(name) = clean(value)
        {
            for class in classes {
                table.entry(class.clone()).or_insert_with(|| name.clone());
            }
        }
    }
}
fn find(table: &HashMap<String, String>, raw: &str) -> Option<String> {
    let mut key = class(raw.trim()).to_ascii_lowercase();
    loop {
        if let Some(name) = table.get(&key) {
            return Some(name.clone());
        }
        // A variant without its own entry takes the base item's name. The
        // maker, type and size always stay, so a size is never guessed.
        let (head, _) = key.rsplit_once('_')?;
        if head.matches('_').count() < 2 {
            return None;
        }
        key = head.to_owned();
    }
}
fn table() -> Table {
    let mut cache = CACHE.lock().unwrap();
    if let Some((at, _, t)) = cache.as_ref()
        && at.elapsed() < Duration::from_secs(30)
    {
        return t.clone();
    }
    let file = fs::metadata(ini())
        .ok()
        .filter(|m| m.is_file() && m.len() <= 64 << 20);
    let stamp = file.and_then(|m| m.modified().ok());
    if let Some((at, old, t)) = cache.as_mut()
        && *old == stamp
    {
        *at = Instant::now();
        return t.clone();
    }
    let t = Arc::new(
        stamp
            .and_then(|_| fs::read(ini()).ok())
            .map(|bytes| {
                let text = String::from_utf8_lossy(&bytes);
                let mut table = parse(&text);
                join(&text, &mut table);
                table
            })
            .unwrap_or_default(),
    );
    *cache = Some((Instant::now(), stamp, t.clone()));
    t
}

/// The name the game shows for exactly this class, never a base item's.
pub fn exact(raw: &str) -> Option<String> {
    table().get(&class(raw.trim()).to_ascii_lowercase()).cloned()
}
/// The names of all classes the test picks.
pub fn of(pick: impl Fn(&str) -> bool) -> HashSet<String> {
    let table = table();
    table.iter().filter(|(class, _)| pick(class)).map(|(_, name)| name.clone()).collect()
}
/// Names to pick from: items, materials and other goods, and ships.
#[derive(Default, Serialize)]
pub struct Lists {
    items: BTreeSet<String>,
    goods: BTreeSet<String>,
    ships: BTreeSet<String>,
    /// Goods counted by the SCU, not by the piece.
    bulk: BTreeSet<String>,
}
fn lists(text: &str) -> Lists {
    let mut out = Lists::default();
    for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
        let key = key.trim_start_matches('\u{feff}').trim().to_ascii_lowercase();
        let key = key.split(',').next().unwrap_or(&key);
        if key.contains("desc") || key.ends_with("_short") {
            continue;
        }
        let list = if key.starts_with("vehicle_name") {
            &mut out.ships
        } else if key.starts_with("items_commodities") {
            &mut out.goods
        } else if key.starts_with(PREFIX) || key.starts_with("item_mining") || (key.starts_with("item") && key.ends_with("_name")) {
            &mut out.items
        } else {
            continue;
        };
        // Some entries are notes of the developers, or descriptions under a name's key.
        let name = clean(value.trim().trim_end_matches("\\n"));
        let plain = |n: &String| {
            n.chars().count() <= 80
                && n.starts_with(|c: char| c.is_alphanumeric() || "\"'\u{201c}\u{2018}".contains(c))
                && !n.contains(['@', '<', '~', '%', '\\'])
        };
        list.extend(name.filter(plain));
    }
    out
}
/// Every name the picker on the pages offers. What the player owns is on it
/// even when the name file is missing.
pub async fn all(State(app): State<Arc<App>>) -> Result<Json<Lists>, StatusCode> {
    tokio::task::spawn_blocking(move || {
        let mut out = if app.feed.simulated {
            let some = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
            Lists {
                items: some(&["Demo Rifle", "Demo Backpack 01", "Demo Undersuit", "Test Item"]),
                goods: some(&["Construction Materials", "Gold", "Gold (Ore)", "Recycled Material Composite", "Test Gold"]),
                ships: some(&["Drake Corsair", "Drake Cutlass Black", "Test Ship"]),
                ..Lists::default()
            }
        } else {
            fs::read(ini()).map(|b| lists(&String::from_utf8_lossy(&b))).unwrap_or_default()
        };
        out.items.extend(app.scan.cases().into_keys().map(|(_, name)| name));
        out.bulk.extend(app.scan.materials().into_iter().map(|m| m.name));
        out.goods.extend(out.bulk.iter().cloned());
        out.ships.extend(app.hangar.models().into_iter().map(|(model, _)| model));
        Json(out)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
/// The name in a title as `exact` gives it, without the tag before it.
pub fn untagged(title: &str) -> String {
    clean(title).unwrap_or_else(|| title.to_owned())
}
/// The display name of one item class, when the file knows it.
pub fn readable(raw: &str) -> Option<String> {
    find(&table(), raw)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    names: Vec<String>,
}
/// Maps each reported name the file knows to its display name. Unknown names
/// are left out and the dashboard tidies those itself.
pub async fn lookup(
    State(app): State<Arc<App>>,
    Json(ask): Json<Ask>,
) -> Result<Json<HashMap<String, String>>, StatusCode> {
    if ask.names.len() > 256
        || ask
            .names
            .iter()
            .any(|n| n.len() > 192 || n.chars().any(char::is_control))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    // The simulator never reads the game folder.
    if app.feed.simulated {
        return Ok(Json(HashMap::new()));
    }
    tokio::task::spawn_blocking(move || {
        let t = table();
        ask.names
            .into_iter()
            .filter_map(|n| find(&t, &n).map(|v| (n, v)))
            .collect()
    })
    .await
    .map(Json)
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[test]
fn readable_weapon_names() {
    let t = parse(
        "\u{feff}item_NameGATS_BallisticGatling_S3=[P-S3] Mantis GT-220 Gatling\r\n\
         item_NameGATS_BallisticGatling_S3_short=[P-S3] Mantis\r\n\
         item_NameKLWE_LaserRepeater_S3,P=CF-337 Panther Repeater\r\n\
         item_DescGATS_BallisticGatling_S3=Weight: 150.0 kg\r\n\
         item_Name_nvs_Shoes_01=Cuesta Shoes\r\n\
         item_NameBroken=<= PLACEHOLDER =>\r\n\
         item_NameEmpty=\r\n",
    );
    assert_eq!(t.len(), 3);
    assert_eq!(find(&t, "nvs_shoes_01").as_deref(), Some("Cuesta Shoes"));
    assert_eq!(
        find(&t, "GATS_BallisticGatling_S3_1000000007041").as_deref(),
        Some("Mantis GT-220 Gatling")
    );
    // Two guns of one class differ only by entity number.
    assert_eq!(
        find(&t, "GATS_BallisticGatling_S3_1000000007042"),
        find(&t, "gats_ballisticgatling_s3")
    );
    assert_eq!(
        find(&t, "KLWE_LaserRepeater_S3_Special_10000000009").as_deref(),
        Some("CF-337 Panther Repeater")
    );
    // Another size is another item, never a variant.
    assert_eq!(find(&t, "GATS_BallisticGatling_S2_1000000007041"), None);
    assert_eq!(find(&t, "Demo laser repeater"), None);
    assert_eq!(class("AMRS_LaserCannon_S3"), "AMRS_LaserCannon_S3");
    assert_eq!(class("Thing_2954"), "Thing_2954");
}
#[test]
#[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
fn names_the_log_spells_otherwise() {
    let text = "Item_Name_Physical_Currency_Scrip_Merc_1=MG Scrip\nthecollector_coin_name,P=Wikelo Favor\nitem_NameGun=Gun\n";
    let mut t = parse(text);
    join(text, &mut t);
    let get = |class: &str| t.get(&class.to_ascii_lowercase()).map(String::as_str);
    assert_eq!(get("Carryable_1H_CY_Physical_Currency_Scrip_Merc_1"), Some("MG Scrip"));
    assert_eq!(get("Carryable_1H_CY_banu_favour_Wikelo"), Some("Wikelo Favor"));
    assert_eq!(get("Gun"), Some("Gun"));
}
#[test]
#[ignore = "Requires the player's own name file in LIVE/data"]
fn local_name_file() {
    let t = table();
    assert!(t.len() > 1000, "{} names", t.len());
    assert_eq!(
        find(&t, "GATS_BallisticGatling_S3_1000000007041").as_deref(),
        Some("Mantis GT-220 Gatling")
    );
    assert!(find(&t, "TOAG_LaserGatling_S2_1000000007043").is_some());
}
#[test]
fn names_to_pick() {
    let l = lists(
        "\u{feff}item_NameGun=[P-S3] Mantis Gatling\nitem_NameGun_short=Mantis\nitem_DescGun=A gun\n\
         items_commodities_iron=Iron (Ore)\nitems_commodities_x=Long text\\n\\nMore\nitem_NameSuit=Racing Suit\\n\n\
         item_NameDev=@mp_eRifle\nitem_NameNone=<-=MISSING=->\nvehicle_NameDRAK_Corsair=Drake Corsair\n\
         vehicle_DescDRAK_Corsair=A ship\nitem_qt_interdicted=INTERDICTED\nitem_fuelpod_grin_name=Gargant\n",
    );
    assert_eq!(Vec::from_iter(l.items), ["Gargant", "Mantis Gatling", "Racing Suit"]);
    assert_eq!(Vec::from_iter(l.goods), ["Iron (Ore)"]);
    assert_eq!(Vec::from_iter(l.ships), ["Drake Corsair"]);
}
#[test]
#[ignore = "Requires the player's own name file in LIVE/data"]
fn local_lists() {
    let text = String::from_utf8_lossy(&fs::read(ini()).unwrap()).into_owned();
    let l = lists(&text);
    println!("{} items, {} goods, {} ships", l.items.len(), l.goods.len(), l.ships.len());
    assert!(l.items.len() > 5000 && l.goods.len() > 100 && l.ships.len() > 100);
    fs::write(".tools/names.json", serde_json::to_string(&l).unwrap()).unwrap();
}
