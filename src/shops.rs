//! What the shops at one place sell, for the "While you're here" page. The
//! game files do not say what a shop sells, so that comes from UEX, where
//! players report it, as the prices do. What an item is and which ships it
//! fits comes from the game files, through scripts/shops.mjs. Like prices.rs,
//! this only downloads and sends nothing about the player.
use crate::{App, blueprints, control::Access, earnings, inventory, prices};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    sync::{Arc, LazyLock},
};

const LISTS: [&str; 3] = ["terminals?type=item", "categories?type=item", "items_prices_all"];
/// What shops sell changes with a patch, not by the hour, and the list is large.
const FRESH: i64 = 6 * 3_600_000;
const AGAIN: i64 = 10 * 60_000;
/// Known to be sold at this many places or fewer: the page calls it uncommon.
const FEW: usize = 3;
/// Other places to name for an item, the cheapest first.
const OTHERS: usize = 6;
const SAMPLE: &str = include_str!("../examples/shops.json");

/// An item as the game files describe it.
#[derive(Deserialize)]
pub(crate) struct Item {
    pub name: String,
    #[serde(rename = "type")]
    pub sort: String,
    pub kind: String,
    pub size: Option<i64>,
    pub grade: Option<String>,
    pub class: Option<String>,
    /// The signal a missile follows.
    pub seeks: Option<String>,
    /// The mount has to carry each of these, for a part made for one ship.
    #[serde(default)]
    pub tags: String,
}
#[derive(Deserialize)]
pub(crate) struct Ship {
    pub name: String,
    /// What its mounts take, as "Cooler:1".
    pub takes: BTreeSet<String>,
    tags: BTreeSet<String>,
    /// What it is sold with: type, size, name and how many.
    #[serde(default)]
    pub load: Vec<(String, i64, String, u32)>,
}
#[derive(Deserialize)]
struct Known {
    ships: BTreeMap<String, Ship>,
    items: HashMap<String, Item>,
    /// Items by their plain name.
    #[serde(skip)]
    named: HashMap<String, Vec<String>>,
}
static KNOWN: LazyLock<Known> = LazyLock::new(|| {
    let mut known: Known = serde_json::from_str(crate::tables::SHOPS).expect("valid shops.json");
    for (id, item) in &known.items {
        known.named.entry(plain(&item.name)).or_default().push(id.clone());
    }
    known.named.values_mut().for_each(|ids| ids.sort());
    known
});
pub(crate) fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
/// Where the page puts a category of the source, what one is called when the
/// game files do not know it, and the game's types it can hold. Food, drinks,
/// clothes, paint and decorations are left out.
fn sorted(category: &str) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    Some(match category {
        "Vehicle Weapons/Guns" => ("ship", "Ship weapon", &["WeaponGun"]),
        "Vehicle Weapons/Missiles" => ("ship", "Missile", &["Missile", "GroundMissile"]),
        "Vehicle Weapons/Bombs" => ("ship", "Bomb", &["Bomb"]),
        "Vehicle Weapons/Missile Racks" => ("ship", "Missile rack", &["MissileLauncher"]),
        "Vehicle Weapons/Bomb Racks" => ("ship", "Bomb rack", &["BombLauncher", "MissileLauncher"]),
        "Vehicle Weapons/Turrets" => ("ship", "Turret or mount", &["Turret"]),
        "Systems/Coolers" => ("ship", "Cooler", &["Cooler"]),
        "Systems/Power Plants" => ("ship", "Power plant", &["PowerPlant"]),
        "Systems/Quantum Drives" => ("ship", "Quantum drive", &["QuantumDrive"]),
        "Systems/Shield Generators" => ("ship", "Shield", &["Shield"]),
        "Propulsion/Jump Modules" => ("ship", "Jump drive", &["JumpDrive"]),
        "Avionics/Radar" => ("ship", "Radar", &["Radar"]),
        "Avionics/Flight Blade" => ("ship", "Flight blade", &["FlightController"]),
        "Module/Module" => ("ship", "Ship module", &["Module"]),
        "Utility/Mining Laser Heads" => ("ship", "Mining laser", &["WeaponMining"]),
        "Utility/Mining Modules" => ("ship", "Mining module", &["MiningModifier"]),
        "Utility/Salvage Beams" => ("ship", "Salvage head", &["SalvageHead"]),
        "Utility/Scraper Beams" => ("ship", "Salvage module", &["SalvageModifier"]),
        "Utility/Tractor Beams" => ("ship", "Tractor beam", &["TractorBeam"]),
        "Utility/External Fuel Tanks" => ("ship", "Fuel pod", &["ExternalFuelTank"]),
        "Utility/Docking Collars" => ("ship", "Refueling nozzle", &[]),
        "Armor/Helmets" => ("armor", "Helmet", &["Char_Armor_Helmet"]),
        "Armor/Torso" => ("armor", "Core", &["Char_Armor_Torso"]),
        "Armor/Arms" => ("armor", "Arms", &["Char_Armor_Arms"]),
        "Armor/Legs" => ("armor", "Legs", &["Char_Armor_Legs"]),
        "Armor/Backpacks" => ("armor", "Backpack", &["Char_Armor_Backpack"]),
        "Undersuits/Undersuits" => ("armor", "Undersuit", &["Char_Armor_Undersuit"]),
        "Personal Weapons/Personal Weapons" => ("weapons", "Personal weapon", &["WeaponPersonal"]),
        "Personal Weapons/Attachments" => ("weapons", "Attachment", &["WeaponAttachment"]),
        "Miscellaneous/Consumables" => ("supplies", "Medical", &["FPS_Consumable"]),
        "Miscellaneous/Container" => ("supplies", "Container", &[]),
        "Utility/Container" => ("supplies", "Storage box", &["InventoryContainer"]),
        "Utility/Gadgets" => ("supplies", "Mining gadget", &["Gadget"]),
        "Utility/Fabricator" => ("supplies", "Fabricator", &[]),
        _ => return None,
    })
}
/// The game's own entry for something a shop sells. The source's name goes
/// first, since some of its ids belong to a similar item.
pub(crate) fn known(good: &Good) -> Option<&'static Item> {
    let (_, _, types) = sorted(&good.category)?;
    let right = |id: &String| KNOWN.items.get(id).filter(|i| types.contains(&i.sort.as_str()));
    let same: Vec<&Item> = KNOWN.named.get(&plain(&good.name)).into_iter().flatten().filter_map(right).collect();
    match same[..] {
        [first, ..] if same.iter().all(|i| i.size == first.size && i.tags == first.tags) => Some(first),
        // Without one of that name, or with several sizes, the id decides.
        _ => right(&good.id),
    }
}
pub(crate) fn fits(ship: &Ship, item: &Item) -> bool {
    let Some(size) = item.size else { return false };
    // Each of these is made for certain ships. One that does not say for
    // which is not offered as a fit.
    let own = matches!(item.sort.as_str(), "FlightController" | "Module" | "BombLauncher");
    !(own && item.tags.is_empty())
        && ship.takes.contains(&format!("{}:{size}", item.sort))
        && item.tags.split([' ', ',']).filter(|t| !t.is_empty()).all(|t| ship.tags.contains(t))
}
/// A ship by its class or by the name the game shows, with its class.
pub(crate) fn ship(name: &str) -> Option<(&'static str, &'static Ship)> {
    let all = || KNOWN.ships.iter().map(|(class, s)| (class.as_str(), s));
    let short = |list: Vec<(&'static str, &'static Ship)>| list.into_iter().min_by_key(|(class, _)| class.len());
    let want = name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    all()
        .find(|(class, _)| class.to_lowercase() == want)
        .or_else(|| short(all().filter(|(_, s)| s.name.to_lowercase() == want).collect()))
        // Some classes end in a mark that not every record has.
        .or_else(|| short(all().filter(|(class, _)| class.to_lowercase().starts_with(&(want.clone() + "_"))).collect()))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Place {
    pub name: String,
    pub system: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Offer {
    pub place: usize,
    pub shop: String,
    pub price: i64,
    /// When a player last reported it.
    pub at: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Good {
    pub name: String,
    category: String,
    /// The game's id, when the source has it.
    id: String,
    pub offers: Vec<Offer>,
}
impl Good {
    fn places(&self) -> usize {
        self.offers.iter().map(|o| o.place).collect::<BTreeSet<_>>().len()
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Table {
    pub at: i64,
    pub places: Vec<Place>,
    pub goods: Vec<Good>,
}
/// The lists as one table. A row without a place, a price or a date is left out.
fn read(lists: &[Value], at: i64) -> Result<Table> {
    let [terminals, categories, sold] = lists else {
        bail!("Three lists expected");
    };
    let rows = |v: &'_ Value| -> Result<Vec<Value>> {
        ensure!(v["status"] == "ok", "The source answered with an error");
        Ok(v["data"].as_array().context("No rows")?.clone())
    };
    let (text, number) = (prices::text, prices::number);
    let mut table = Table { at, ..Default::default() };
    let mut shops: HashMap<i64, (usize, String)> = HashMap::new();
    for t in rows(terminals)? {
        if number(&t["is_available_live"]) == 0 {
            continue;
        }
        let at = ["space_station_name", "outpost_name", "city_name", "displayname"];
        let (Some(name), Some(system)) = (at.iter().find_map(|k| text(&t[*k])), text(&t["star_system_name"])) else {
            continue;
        };
        let name = match name.as_str() {
            "Green Imperial Housing Exchange" => "GrimHEX".into(),
            // "Pyro Gateway (Stanton)" has its system beside it already.
            _ => name.strip_suffix(&format!(" ({system})")).unwrap_or(&name).to_owned(),
        };
        let place = Place { name, system };
        let index = table.places.iter().position(|p| *p == place).unwrap_or_else(|| {
            table.places.push(place.clone());
            table.places.len() - 1
        });
        // "Ship Weapons - Crusader Showroom - Orison" at Orison.
        let full = text(&t["name"]).unwrap_or_default();
        let mut parts: Vec<_> = full.split(" - ").map(str::trim).collect();
        let last = parts.last().map(|l| plain(l)).unwrap_or_default();
        let here = plain(&table.places[index].name);
        if parts.len() > 1 && (here.starts_with(&last) || last.starts_with(&here) || last.contains("gateway")) {
            parts.pop();
        }
        shops.insert(number(&t["id"]), (index, parts.join(", ")));
    }
    let categories: HashMap<i64, String> = rows(categories)?
        .iter()
        .filter_map(|c| Some((number(&c["id"]), format!("{}/{}", text(&c["section"])?, text(&c["name"])?))))
        .collect();
    let mut goods: BTreeMap<i64, Good> = BTreeMap::new();
    for row in rows(sold)? {
        let (Some(name), Some(category), Some((place, shop))) = (
            text(&row["item_name"]),
            categories.get(&number(&row["id_category"])),
            shops.get(&number(&row["id_terminal"])),
        ) else {
            continue;
        };
        let offer = Offer {
            place: *place,
            shop: shop.clone(),
            price: number(&row["price_buy"]),
            at: number(&row["date_modified"]) * 1000,
        };
        if offer.price == 0 || offer.at == 0 || sorted(category).is_none() {
            continue;
        }
        goods
            .entry(number(&row["id_item"]))
            .or_insert_with(|| Good {
                name,
                category: category.clone(),
                id: text(&row["item_uuid"]).unwrap_or_default(),
                offers: vec![],
            })
            .offers
            .push(offer);
    }
    table.goods = goods.into_values().collect();
    ensure!(!table.goods.is_empty(), "No shop items in the answer");
    Ok(table)
}
fn download(mut key: Option<String>, at: i64) -> Result<Table> {
    let agent = prices::agent();
    let mut lists = vec![];
    for list in LISTS {
        let mut answer = prices::fetch(&agent, list, key.as_deref())?;
        // The lists are open to everyone. The Prices page says when a key is bad.
        if matches!(answer, Err(401 | 403)) && key.take().is_some() {
            answer = prices::fetch(&agent, list, None)?;
        }
        match answer {
            Ok(value) => lists.push(value),
            Err(status) => bail!("Status {status}"),
        }
    }
    read(&lists, at)
}

#[derive(Default)]
struct Inner {
    table: Arc<Table>,
    tried: i64,
    busy: bool,
    failed: bool,
}
pub struct Shops {
    path: Option<String>,
    on: bool,
    inner: Mutex<Inner>,
}
impl Shops {
    pub fn open(mock: bool, on: bool) -> Self {
        if mock {
            let table = Arc::new(sample(earnings::now()));
            return Self { path: None, on: false, inner: Mutex::new(Inner { table, ..Default::default() }) };
        }
        Self::at(".local/shops-live.json", on)
    }
    fn at(path: &str, on: bool) -> Self {
        let table: Table = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .filter(|t: &Table| t.goods.iter().flat_map(|g| &g.offers).all(|o| o.place < t.places.len()))
            .unwrap_or_default();
        Self { path: Some(path.into()), on, inner: Mutex::new(Inner { table: Arc::new(table), ..Default::default() }) }
    }
    /// Whether a download is due now. If so, the caller has to do it.
    fn claim(&self, now: i64) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let due = !(0..FRESH).contains(&(now - inner.table.at));
        let waited = !inner.failed || !(0..AGAIN).contains(&(now - inner.tried));
        if !self.on || inner.busy || !due || !waited {
            return false;
        }
        inner.busy = true;
        inner.tried = now;
        true
    }
    fn finish(&self, got: Result<Table>) {
        let mut inner = self.inner.lock().unwrap();
        inner.busy = false;
        inner.failed = got.is_err();
        match got {
            Ok(table) => {
                if let Some(path) = &self.path
                    && let Err(error) = prices::keep(path, &table)
                {
                    tracing::warn!(%error, "Shop list not kept for offline use");
                }
                inner.table = Arc::new(table);
            }
            Err(error) => tracing::warn!(%error, "Shop list not downloaded"),
        }
    }
}
/// A made-up list for the simulator, with ages that stay the same.
fn sample(now: i64) -> Table {
    let lists: Vec<Value> = serde_json::from_str(SAMPLE).expect("valid sample shops");
    let mut table = read(&lists, now - 12 * 60_000).expect("sample shops");
    for offer in table.goods.iter_mut().flat_map(|g| &mut g.offers) {
        offer.at = now - offer.at;
    }
    table
}
/// The place with shops that a location names. The game sends the location
/// outermost first, as "Nyx System / Delamar / Levski", and the log a name of
/// its own, such as "ARC-L1" or "Pyro to Stanton gateway".
fn place(places: &[Place], location: &str) -> Option<usize> {
    let low = |s: &str| plain(s.strip_suffix(" Station").unwrap_or(s));
    let parts: Vec<&str> = location.split(" / ").map(str::trim).collect();
    let system = parts[0].split(' ').next().unwrap_or_default();
    parts.iter().rev().find_map(|part| {
        let gate = part.strip_suffix(" gateway").and_then(|g| g.split_once(" to "));
        let (name, system) = match gate {
            Some((from, to)) => (format!("{to} Gateway"), from),
            None => ((*part).to_owned(), system),
        };
        let want = low(&name);
        // "ARC-L1" is short for "ARC-L1 Wide Forest Station".
        let point = name.len() == 6 && name.as_bytes()[3] == b'-' && name.as_bytes()[4] == b'L';
        let same = |p: &Place| {
            let have = low(&p.name);
            !want.is_empty() && (have == want || point && have.starts_with(&want))
        };
        // Two systems have a Stanton Gateway each.
        let near = places.iter().position(|p| same(p) && p.system.eq_ignore_ascii_case(system));
        let mut all = places.iter().enumerate().filter(|(_, p)| same(p));
        near.or_else(|| all.next().filter(|_| all.next().is_none()).map(|(i, _)| i))
    })
}
/// What is sold at one place, each item once.
fn rows(table: &Table, at: usize, ship: Option<&Ship>, own: &HashMap<String, i64>, craft: &BTreeSet<String>) -> Vec<Value> {
    let mut rows = vec![];
    for good in &table.goods {
        let mut here: Vec<&Offer> = good.offers.iter().filter(|o| o.place == at).collect();
        let Some((group, kind, _)) = sorted(&good.category).filter(|_| !here.is_empty()) else { continue };
        here.sort_by_key(|o| (o.price, -o.at));
        let mut others: Vec<&Offer> = good.offers.iter().filter(|o| o.place != at).collect();
        others.sort_by_key(|o| (o.price, -o.at));
        let mut seen = BTreeSet::new();
        others.retain(|o| seen.insert(o.place));
        let item = known(good);
        let names = [plain(&good.name), item.map(|i| plain(&i.name)).unwrap_or_default()];
        let has = names.iter().find_map(|n| own.get(n));
        rows.push(json!({
            "name":good.name,"group":group,"sort":item.map(|i| &i.sort),"kind":item.map_or(kind, |i| &i.kind),
            "size":item.and_then(|i| i.size),"grade":item.and_then(|i| i.grade.as_ref()),
            "class":item.and_then(|i| i.class.as_ref()),
            "fits":item.zip(ship).is_some_and(|(i, s)| fits(s, i)),
            "here":here.iter().map(|o| json!([o.shop, o.price, o.at])).collect::<Vec<_>>(),
            "others":others.iter().take(OTHERS).map(|o| json!([o.place, o.price, o.at])).collect::<Vec<_>>(),
            "places":good.places(),"few":good.places() <= FEW,
            "own":has,"craft":names.iter().any(|n| craft.contains(n)),
        }));
    }
    rows.sort_by_key(|r| r["name"].as_str().map(str::to_lowercase));
    rows
}
/// The game's item of that name, for a purchase the log names.
pub(crate) fn item(name: &str) -> Option<&'static Item> {
    KNOWN.named.get(&plain(name))?.iter().filter_map(|id| KNOWN.items.get(id)).find(|i| i.size.is_some())
}
/// Every item of the game files that has a size.
pub(crate) fn items() -> impl Iterator<Item = &'static Item> {
    KNOWN.items.values().filter(|i| i.size.is_some())
}
/// The whole list, whether a download runs, and whether the last one failed.
pub(crate) fn stock(app: &App) -> (Arc<Table>, bool, bool) {
    let inner = app.shops.inner.lock().unwrap();
    (inner.table.clone(), inner.busy, inner.failed)
}
pub(crate) fn refresh(app: &Arc<App>) {
    if !app.shops.claim(earnings::now()) {
        return;
    }
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let key = fs::read(prices::KEY).ok().and_then(prices::unlock);
        app.shops.finish(download(key, earnings::now()));
    });
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
    /// Another place than the one the player is at, as "Levski, Nyx".
    place: Option<String>,
    /// Another ship than the one the player came in, by class.
    ship: Option<String>,
}
fn view(app: &App, ask: &Ask, control: bool) -> Value {
    let (table, busy, failed) = {
        let inner = app.shops.inner.lock().unwrap();
        (inner.table.clone(), inner.busy, inner.failed)
    };
    let frame = app.feed.display.borrow().clone();
    let d = &frame["data"];
    let called = |p: &Place| format!("{}, {}", p.name, p.system);
    let picked = ask.place.as_ref().filter(|p| !p.is_empty());
    let at = match picked {
        Some(p) => table.places.iter().position(|x| called(x) == *p),
        // The log is behind the game by a moment, and also names places the
        // game's location does not.
        None => d["location"]
            .as_str()
            .and_then(|l| place(&table.places, l))
            .or_else(|| app.inventory.docked_at().and_then(|l| place(&table.places, &l))),
    };
    let chosen = ask.ship.as_ref().filter(|s| !s.is_empty());
    let vessel = match chosen {
        Some(class) => ship(class),
        // The one the player sits in, else the last one the log saw them board.
        None => d["vehicleClass"].as_str().and_then(ship).or_else(|| {
            let name = app.inventory.vessel()?;
            ship(&name).or_else(|| ship(&app.hangar.lookup(&name, "")?.1))
        }),
    };
    let (mut own, mut craft) = (HashMap::new(), BTreeSet::new());
    if control {
        if !app.feed.simulated {
            for i in inventory::owned(&app.inventory.view(&app.scan.found())) {
                *own.entry(plain(i["name"].as_str().unwrap_or_default())).or_default() += i["n"].as_i64().unwrap_or(0);
            }
        } else {
            own.insert(plain("CF-227 Badger Repeater"), 2);
        }
        let have = app.blueprints.owned();
        let mine = blueprints::items().iter().filter(|i| i["id"].as_str().is_some_and(|id| have.contains_key(id)));
        craft.extend(mine.filter_map(|i| i["name"].as_str()).map(plain));
    }
    let mut fleet: Vec<(String, &str)> = vec![];
    if control {
        for (model, class) in app.hangar.models() {
            if let Some((class, _)) = ship(&class) {
                fleet.push((model, class));
            }
        }
        fleet.dedup();
    }
    json!({
        "at":table.at,"busy":busy,"failed":failed,"on":app.shops.on || app.shops.path.is_none(),
        "places":table.places,"place":at,"picked":picked.is_some(),
        "ship":vessel.map(|(class, s)| json!({"class":class,"name":s.name})),
        "fleet":fleet.iter().map(|(name, class)| json!({"name":name,"class":class})).collect::<Vec<_>>(),
        "few":FEW,
        // What is on each mount now, to hold what is on sale against.
        "fitted":vessel.filter(|_| control).map(|(class, _)| app.fitted.slots(class)),
        "rows":at.map(|at| rows(&table, at, vessel.map(|v| v.1), &own, &craft)).unwrap_or_default(),
    })
}
pub async fn get(State(app): State<Arc<App>>, Extension(access): Extension<Access>, Query(ask): Query<Ask>) -> Response {
    refresh(&app);
    let mut view = view(&app, &ask, access.control);
    let mark = crate::fixed::mark(&view);
    if ask.seen.as_deref() == Some(&mark) {
        return StatusCode::NO_CONTENT.into_response();
    }
    view["mark"] = mark.into();
    // Ages count from this clock, since a tablet's own may be wrong.
    view["now"] = earnings::now().into();
    Json(view).into_response()
}

/// The real list, for tests that ask for it.
#[cfg(test)]
pub(crate) fn real() -> Table {
    download(None, earnings::now()).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn item(name: &str, sort: &str) -> &'static Item {
        KNOWN.items.values().find(|i| i.name == name && i.sort == sort).unwrap()
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn parts_fit_the_ship() {
        // A ground vehicle's missile has the size of a ship's, but no ship takes it.
        assert_eq!(item("Marksman I-G Missile", "GroundMissile").size, Some(1));
        assert!(!KNOWN.ships["DRAK_Cutter"].takes.contains("GroundMissile:1"));
        assert!(fits(&KNOWN.ships["DRAK_Cutter"], item("Marksman I Missile", "Missile")));
        assert!(fits(&KNOWN.ships["TMBL_Cyclone_AA"], item("Dominator II-G Missile", "GroundMissile")));
        let gladius = ship("Aegis Gladius").unwrap();
        assert_eq!(gladius.0, "AEGS_Gladius");
        assert_eq!(ship("aegs_gladius").unwrap().0, "AEGS_Gladius");
        assert_eq!(ship("RSI_Constellation_Andromeda").unwrap().0, "RSI_Constellation_Andromeda_GS");
        assert!(ship("").is_none() && ship("Nothing").is_none());
        let fit = |name, sort| fits(gladius.1, item(name, sort));
        // Size 3 guns, size 1 components.
        assert!(fit("CF-337 Panther Repeater", "WeaponGun"));
        assert!(!fit("CF-227 Badger Repeater", "WeaponGun"));
        assert!(!fit("CF-447 Rhino Repeater", "WeaponGun"));
        assert!(KNOWN.items.values().filter(|i| i.sort == "Cooler").all(|i| fits(gladius.1, i) == (i.size == Some(1) && i.tags.is_empty())));
        // Made for one ship.
        assert!(fit("Gladius TSB Flight Blade", "FlightController"));
        assert!(!fit("Arrow TSB Flight Blade", "FlightController"));
        assert!(!fit("Arbor MH1 Mining Laser", "WeaponMining"));
        assert!(fits(ship("MISC Prospector").unwrap().1, item("Arbor MH1 Mining Laser", "WeaponMining")));
        // Nothing worn fits a ship.
        assert!(KNOWN.items.values().filter(|i| i.sort.starts_with("Char_")).all(|i| !fits(gladius.1, i)));
    }
    #[test]
    fn finds_the_place() {
        let p = |name: &str, system: &str| Place { name: name.into(), system: system.into() };
        let all = [
            p("Levski", "Nyx"),
            p("ARC-L1 Wide Forest Station", "Stanton"),
            p("Stanton Gateway", "Nyx"),
            p("Stanton Gateway", "Pyro"),
            p("Checkmate Station", "Pyro"),
            p("Area 18", "Stanton"),
            p("GrimHEX", "Stanton"),
        ];
        let at = |l: &str| place(&all, l);
        assert_eq!(at("Nyx System / Delamar / Levski"), Some(0));
        assert_eq!(at("ARC-L1"), Some(1));
        assert_eq!(at("Stanton System / ArcCorp / ARC-L1 Wide Forest Station"), Some(1));
        assert_eq!(at("Pyro System / Stanton Gateway"), Some(3));
        assert_eq!(at("Nyx to Stanton gateway"), Some(2));
        // Which of the two is not known.
        assert_eq!(at("Stanton Gateway"), None);
        assert_eq!((at("Checkmate"), at("Area18"), at("Grim HEX")), (Some(4), Some(5), Some(6)));
        // Inside a place, the place still counts. In space there is none.
        assert_eq!(at("Stanton System / ArcCorp / Area18 / Plaza"), Some(5));
        assert_eq!((at("Stanton / microTech"), at(""), at("ARC-L2")), (None, None, None));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn lists_what_a_place_sells() {
        let now = 1_800_000_000_000;
        let t = sample(now);
        let levski = t.places.iter().position(|p| p.name == "Levski").unwrap();
        let own = HashMap::from([(plain("CF-337 Panther Repeater"), 2)]);
        let craft = BTreeSet::from([plain("CF-337 Panther Repeater")]);
        let list = rows(&t, levski, ship("Aegis Gladius").map(|s| s.1), &own, &craft);
        let row = |name: &str| list.iter().find(|r| r["name"] == name);
        let gun = row("CF-337 Panther Repeater").unwrap();
        assert_eq!((&gun["group"], &gun["kind"], &gun["size"]), (&json!("ship"), &json!("Ship weapon"), &json!(3)));
        assert_eq!((&gun["fits"], &gun["own"], &gun["craft"]), (&json!(true), &json!(2), &json!(true)));
        // Two desks sell it here, the cheaper one first.
        assert_eq!(gun["here"].as_array().unwrap().len(), 2);
        assert_eq!(gun["here"][0][0], "Teach's Item Shop");
        assert_eq!(gun["few"], false);
        // The game files name the exact size where the id is a wrong one.
        assert_eq!(row("CF-227 Badger Repeater").unwrap()["size"], 2);
        assert_eq!(row("CF-227 Badger Repeater").unwrap()["few"], true);
        // Food and clothes are not listed, nor what is only sold elsewhere.
        assert!(row("Demo Burrito").is_none() && row("Demo Shirt").is_none());
        assert!(row("CF-447 Rhino Repeater").is_none());
        // The game files do not know this one, so it has no size and no fit.
        let odd = row("Demo Cooler").unwrap();
        assert_eq!((&odd["kind"], &odd["size"], &odd["fits"]), (&json!("Cooler"), &Value::Null, &json!(false)));
        // Without a ship nothing fits.
        assert!(rows(&t, levski, None, &own, &craft).iter().all(|r| r["fits"] == false));
    }
    #[test]
    fn keeps_the_old_list_when_a_download_fails() {
        let path = std::env::temp_dir().join(format!("dogleg-shops-{}.json", rand::random::<u64>()));
        let path = path.to_str().unwrap().to_owned();
        let now = 1_800_000_000_000;
        let shops = Shops::at(&path, true);
        assert!(shops.claim(now) && !shops.claim(now));
        shops.finish(Ok(Table { at: now, ..sample(now) }));
        assert!(!shops.claim(now + FRESH - 1) && shops.claim(now + FRESH));
        shops.finish(Err(anyhow::anyhow!("offline")));
        assert_eq!(shops.inner.lock().unwrap().table.at, now);
        assert!(!shops.claim(now + FRESH + AGAIN - 1) && shops.claim(now + FRESH + AGAIN));
        let offline = Shops::at(&path, false);
        assert_eq!(offline.inner.lock().unwrap().table.goods.len(), sample(now).goods.len());
        assert!(!offline.claim(now + 2 * FRESH));
        let _ = fs::remove_file(path);
    }
    #[test]
    #[ignore = "Reads this PC's own list of places, from the Dogleg folder, and downloads the real list"]
    fn local_places() {
        let t = download(None, earnings::now()).unwrap();
        let book: Value = serde_json::from_slice(&fs::read(".local/inventory-live.json").unwrap()).unwrap();
        let raw: BTreeSet<_> = book["places"].as_object().unwrap().values().filter_map(Value::as_str).collect();
        for raw in raw {
            let name = inventory::title(Some(raw));
            println!("{raw} = {name}: {:?}", place(&t.places, &name).map(|i| &t.places[i]));
        }
        let names: Value = serde_json::from_slice(&fs::read(".local/vehicle-names.json").unwrap()).unwrap();
        for (name, class) in names.as_object().unwrap() {
            println!("{name}: {:?}, {:?}", ship(name).map(|s| s.0), ship(class.as_str().unwrap()).map(|s| s.0));
        }
    }
    #[test]
    #[ignore = "Downloads the real list"]
    fn real_list() {
        let t = download(None, earnings::now()).unwrap();
        println!("{} goods, {} places, {} bytes", t.goods.len(), t.places.len(), serde_json::to_vec(&t).unwrap().len());
        let craft = BTreeSet::new();
        for (at, p) in t.places.iter().enumerate() {
            let list = rows(&t, at, ship("Aegis Gladius").map(|s| s.1), &HashMap::new(), &craft);
            let n = |f: &dyn Fn(&&Value) -> bool| list.iter().filter(f).count();
            let desks: BTreeSet<_> = list.iter().flat_map(|r| r["here"].as_array().unwrap()).map(|o| o[0].to_string()).collect();
            println!("{}, {}: {} rows, {} ship, {} fit, {} few, {} bytes, {desks:?}", p.name, p.system, list.len(),
                n(&|r| r["group"] == "ship"), n(&|r| r["fits"] == true), n(&|r| r["few"] == true), json!(list).to_string().len());
        }
        let missing: Vec<_> = t.goods.iter().filter(|g| known(g).is_none()).map(|g| &g.name).collect();
        println!("{} not in the game files: {missing:?}", missing.len());
        if let Ok(name) = std::env::var("DOGLEG_PLACE") {
            let at = place(&t.places, &name).unwrap();
            for r in rows(&t, at, ship("Aegis Gladius").map(|s| s.1), &HashMap::new(), &craft).iter().filter(|r| r["fits"] == true) {
                println!("{} | {} | S{} | {} | {}", r["name"], r["kind"], r["size"], r["here"][0], r["places"]);
            }
        }
        assert!(t.goods.len() > 1000 && t.places.len() > 80);
    }
}
