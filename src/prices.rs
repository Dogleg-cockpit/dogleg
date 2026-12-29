//! What goods sell for and where, from the community price list at UEX. CIG has
//! no price feed. Dogleg only downloads: a request names the list it wants
//! and, when the player saved one, carries their UEX key. Nothing about the
//! player, the game or this PC is sent. The last list is kept here, so prices
//! stay readable offline, each with its own age.
use crate::{App, control::Access, devices::protect, earnings, inventory, past};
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
    collections::{BTreeMap, HashMap},
    fs,
    sync::Arc,
    time::Duration,
};

const HOST: &str = "https://api.uexcorp.space/2.0/";
const LISTS: [&str; 4] = [
    "terminals?type=commodity",
    "terminals?type=commodity_raw",
    "commodities_prices_all",
    "commodities_raw_prices_all",
];
/// The source allows a list to be reused for half an hour. An hour is kinder.
const FRESH: i64 = 3_600_000;
/// Prices nobody confirmed for this long come after all others, as on the
/// Prices page.
const OLD: i64 = 14 * 86_400_000;
/// After a failure, not before this.
const AGAIN: i64 = 10 * 60_000;
const LARGEST: u64 = 16 << 20;
pub(crate) const KEY: &str = ".local/uex.dpapi";
const SAMPLE: &str = include_str!("../examples/prices.json");

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Place {
    name: String,
    system: String,
    /// The desk, such as "Admin" or "TDD".
    desk: String,
}
/// One place that buys something.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Offer {
    /// Position in the list of places.
    place: usize,
    /// aUEC for each SCU.
    price: i64,
    /// How full the place is, 1 empty to 7 full. 0 when nobody said.
    stock: i64,
    /// SCU it is expected to take. 0 when nobody said.
    takes: i64,
    /// When a player last reported it.
    at: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Good {
    name: String,
    /// "salvage", "ore" or "cargo".
    kind: String,
    /// Sold unrefined, at a refinery's ore desk.
    raw: bool,
    offers: Vec<Offer>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Table {
    /// When it was downloaded.
    at: i64,
    places: Vec<Place>,
    goods: Vec<Good>,
    /// Where each refined good can be bought, for the Crafting page.
    #[serde(default)]
    shops: BTreeMap<String, Vec<Offer>>,
}
pub(crate) fn text(v: &Value) -> Option<String> {
    let s: String = v
        .as_str()?
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}
/// A number the source may send as text.
pub(crate) fn number(v: &Value) -> i64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && (0. ..1e12).contains(n))
        .map_or(0, |n| n.round() as i64)
}
/// The lists as one table. A row without a place, a price or a date is left out.
fn read(lists: &[Value], at: i64) -> Result<Table> {
    let [first, second, refined, raw] = lists else {
        bail!("Four lists expected");
    };
    let rows = |v: &Value| -> Result<Vec<Value>> {
        ensure!(v["status"] == "ok", "The source answered with an error");
        Ok(v["data"].as_array().context("No rows")?.clone())
    };
    let mut table = Table {
        at,
        ..Default::default()
    };
    let mut seats = HashMap::new();
    for t in rows(first)?.iter().chain(&rows(second)?) {
        if number(&t["is_available_live"]) == 0 {
            continue;
        }
        let (Some(name), Some(system)) = (
            text(&t["displayname"]).or_else(|| text(&t["name"])),
            text(&t["star_system_name"]),
        ) else {
            continue;
        };
        // "Admin - ARC-L1" is the Admin desk. A name of one part has no desk.
        let desk = text(&t["name"])
            .and_then(|n| n.split_once(" - ").map(|(desk, _)| desk.to_owned()))
            .unwrap_or_default();
        seats.insert(number(&t["id"]), table.places.len());
        table.places.push(Place { name, system, desk });
    }
    let mut goods: BTreeMap<String, Good> = BTreeMap::new();
    for (list, raw) in [(rows(refined)?, false), (rows(raw)?, true)] {
        for row in &list {
            let (Some(name), Some(place)) = (
                text(&row["commodity_name"]),
                seats.get(&number(&row["id_terminal"])),
            ) else {
                continue;
            };
            let sold = Offer {
                place: *place,
                price: number(&row["price_buy"]),
                stock: Some(number(&row["status_buy"])).filter(|n| *n <= 7).unwrap_or(0),
                takes: number(&row["scu_buy"]),
                at: number(&row["date_modified"]) * 1000,
            };
            if !raw && sold.price > 0 && sold.at > 0 {
                table.shops.entry(name.clone()).or_default().push(sold);
            }
            let offer = Offer {
                place: *place,
                price: number(&row["price_sell"]),
                stock: Some(number(&row["status_sell"])).filter(|n| *n <= 7).unwrap_or(0),
                takes: number(&row["scu_sell"]),
                at: number(&row["date_modified"]) * 1000,
            };
            if offer.price == 0 || offer.at == 0 {
                continue;
            }
            goods
                .entry(name.clone())
                .or_insert_with(|| Good {
                    kind: match earnings::goods(&name) {
                        "Salvage sold" => "salvage",
                        "Ore and minerals sold" => "ore",
                        _ => "cargo",
                    }
                    .into(),
                    name,
                    raw,
                    offers: vec![],
                })
                .offers
                .push(offer);
        }
    }
    table.goods = goods.into_values().collect();
    ensure!(!table.goods.is_empty(), "No prices in the answer");
    Ok(table)
}
/// The key as `Set-UexKey.ps1` saved it. Read for each download, so a new one
/// needs no restart, and never logged or shown.
pub(crate) fn unlock(mut sealed: Vec<u8>) -> Option<String> {
    let mut bytes = protect(&mut sealed, false).ok()?;
    let wide: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    bytes.fill(0);
    let key = String::from_utf16(&wide).ok()?.trim().to_owned();
    (!key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic())).then_some(key)
}
/// One list. The outer error is the connection, the inner one a status.
pub(crate) fn fetch(agent: &ureq::Agent, list: &str, key: Option<&str>) -> Result<Result<Value, u16>> {
    let mut ask = agent.get(format!("{HOST}{list}"));
    if let Some(key) = key {
        ask = ask.header("Authorization", format!("Bearer {key}"));
    }
    let mut answer = ask.call()?;
    if answer.status() != 200 {
        return Ok(Err(answer.status().as_u16()));
    }
    let bytes = answer
        .body_mut()
        .with_config()
        .limit(LARGEST)
        .read_to_vec()?;
    Ok(Ok(serde_json::from_slice(&bytes)?))
}
pub(crate) fn agent() -> ureq::Agent {
    // The provider main.rs uses too.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(40)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(provider))
                .build(),
        )
        .build()
        .into()
}
/// All lists, and whether the source turned the key down.
fn download(mut key: Option<String>, at: i64) -> Result<(Table, bool)> {
    let agent = agent();
    let mut refused = false;
    let mut lists = vec![];
    for list in LISTS {
        let mut answer = fetch(&agent, list, key.as_deref())?;
        // The lists are open to everyone, so a bad key costs nothing.
        if matches!(answer, Err(401 | 403)) && key.is_some() {
            refused = true;
            key = None;
            answer = fetch(&agent, list, None)?;
        }
        match answer {
            Ok(value) => lists.push(value),
            Err(status) => bail!("Status {status}"),
        }
    }
    Ok((read(&lists, at)?, refused))
}

#[derive(Default)]
struct Inner {
    table: Arc<Table>,
    /// The last attempt, and whether it is still running.
    tried: i64,
    busy: bool,
    failed: bool,
    refused: bool,
}
pub struct Market {
    path: Option<String>,
    on: bool,
    inner: Mutex<Inner>,
}
impl Market {
    pub fn open(mock: bool, on: bool) -> Self {
        if mock {
            let table = sample(earnings::now());
            return Self {
                path: None,
                on: false,
                inner: Mutex::new(Inner {
                    table: Arc::new(table),
                    ..Default::default()
                }),
            };
        }
        Self::at(".local/prices-live.json", on)
    }
    fn at(path: &str, on: bool) -> Self {
        let table: Table = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .filter(|t: &Table| {
                t.goods
                    .iter()
                    .map(|g| &g.offers)
                    .chain(t.shops.values())
                    .all(|offers| offers.iter().all(|o| o.place < t.places.len()))
            })
            .unwrap_or_default();
        Self {
            path: Some(path.into()),
            on,
            inner: Mutex::new(Inner {
                table: Arc::new(table),
                ..Default::default()
            }),
        }
    }
    /// Whether a download is due now. If so, the caller has to do it.
    fn claim(&self, now: i64) -> bool {
        let mut inner = self.inner.lock().unwrap();
        // A clock set back must not keep an old list for good.
        let due = !(0..FRESH).contains(&(now - inner.table.at));
        let waited = !inner.failed || !(0..AGAIN).contains(&(now - inner.tried));
        if !self.on || inner.busy || !due || !waited {
            return false;
        }
        inner.busy = true;
        inner.tried = now;
        true
    }
    fn finish(&self, got: Result<(Table, bool)>) {
        let mut inner = self.inner.lock().unwrap();
        inner.busy = false;
        inner.failed = got.is_err();
        match got {
            Ok((table, refused)) => {
                if let Some(path) = &self.path
                    && let Err(error) = keep(path, &table)
                {
                    tracing::warn!(%error, "Prices not kept for offline use");
                }
                inner.table = Arc::new(table);
                inner.refused = refused;
            }
            // Holds the connection error or a status, never the key.
            Err(error) => tracing::warn!(%error, "Prices not downloaded"),
        }
    }
    /// Where a load of refined goods sells best, amounts in hundredths of an
    /// SCU: the three best places, and the best one of every other system.
    /// Counted as the Prices page does: no place pays for more than it is
    /// expected to take, and a full one pays nothing.
    pub fn buyers(&self, load: &[(&str, i64)], now: i64) -> Value {
        let table = self.inner.lock().unwrap().table.clone();
        struct Buyer {
            place: String,
            system: String,
            pays: f64,
            /// aUEC for an SCU, and the SCU it is expected to take, by material.
            lines: Vec<Value>,
            at: i64,
        }
        let mut all: Vec<Buyer> = vec![];
        for (name, amount) in load {
            let scu = *amount as f64 / 100.;
            let good = table.goods.iter().find(|g| !g.raw && g.name.eq_ignore_ascii_case(name));
            let mut offers: Vec<_> = good.into_iter().flat_map(|g| &g.offers).filter(|o| o.stock != 7).collect();
            offers.sort_by_key(|o| std::cmp::Reverse(o.price));
            for o in offers {
                let p = &table.places[o.place];
                let sold = if o.takes > 0 { scu.min(o.takes as f64) } else { scu };
                let line = json!({"name":name,"price":o.price,"takes":o.takes,"stock":o.stock,"scu":sold});
                match all.iter_mut().find(|b| b.place == p.name && b.system == p.system) {
                    // One place can have two desks. The better one counts.
                    Some(b) if b.lines.iter().any(|l| l["name"] == *name) => {}
                    Some(b) => {
                        b.pays += sold * o.price as f64;
                        b.at = b.at.min(o.at);
                        b.lines.push(line);
                    }
                    None => all.push(Buyer {
                        place: p.name.clone(),
                        system: p.system.clone(),
                        pays: sold * o.price as f64,
                        lines: vec![line],
                        at: o.at,
                    }),
                }
            }
        }
        all.sort_by(|a, b| (now - a.at > OLD).cmp(&(now - b.at > OLD)).then(b.pays.total_cmp(&a.pays)).then(b.at.cmp(&a.at)));
        let mut systems: Vec<String> = vec![];
        let mut n = 0;
        all.retain(|b| {
            n += 1;
            let new = !systems.contains(&b.system);
            if new {
                systems.push(b.system.clone());
            }
            n <= 3 || new && now - b.at <= OLD
        });
        let row = |b: &Buyer| json!({"place":b.place,"system":b.system,"pays":b.pays.round() as i64,"lines":b.lines,"at":b.at,"old":now - b.at > OLD});
        all.iter().map(row).collect()
    }
    fn view(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        json!({
            "at":inner.table.at,"places":inner.table.places,"goods":inner.table.goods,
            "shops":inner.table.shops,
            "busy":inner.busy,"failed":inner.failed,"on":self.on || self.path.is_none(),
            "refused":inner.refused,
        })
    }
}
pub(crate) fn keep(path: &str, table: &impl Serialize) -> Result<()> {
    let tmp = format!("{path}.tmp");
    fs::write(&tmp, serde_json::to_vec(table)?)?;
    fs::rename(&tmp, path)?;
    Ok(())
}
/// Made-up prices for the simulator, with ages that stay the same.
fn sample(now: i64) -> Table {
    let lists: Vec<Value> = serde_json::from_str(SAMPLE).expect("valid sample prices");
    let mut table = read(&lists, now - 12 * 60_000).expect("sample prices");
    // The sample gives each date as an age in seconds.
    let shops = table.shops.values_mut().flatten();
    for offer in table.goods.iter_mut().flat_map(|g| &mut g.offers).chain(shops) {
        offer.at = now - offer.at;
    }
    table
}
/// Start a download when the list is old. Displays get what there is meanwhile.
pub(crate) fn refresh(app: &Arc<App>) {
    if !app.prices.claim(earnings::now()) {
        return;
    }
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let key = fs::read(KEY).ok().and_then(unlock);
        app.prices.finish(download(key, earnings::now()));
    });
}
#[derive(Deserialize)]
pub struct Ask {
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
    /// Also say what the player owns.
    #[serde(default)]
    own: bool,
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(ask): Query<Ask>,
) -> Response {
    refresh(&app);
    let mut view = app.prices.view();
    // What the player sold is theirs, so it follows the earnings report's rule.
    view["sold"] = if access.control {
        app.feed.earnings.lately().into()
    } else {
        json!([])
    };
    view["gear"] = match (access.control, &app.prices.path) {
        (false, _) => json!([]),
        (true, Some(_)) => app.feed.earnings.gear().into(),
        // A made-up sale for the simulator.
        (true, None) => json!([{"name":"BR-2 Shotgun","price":431,"place":"Levski","at":view["at"]}]),
    };
    // The player's own sales from the logs, and what terminals they opened had
    // for sale. The price list knows neither.
    let (mine, stock) = if access.control {
        let (events, _) = app.runs.events();
        (past::sales(&events), past::stock(&events))
    } else {
        Default::default()
    };
    if let Some(names) = view["sold"].as_array_mut() {
        for s in mine.iter().rev() {
            if !names.iter().any(|n| n == s.name.as_str()) {
                names.push(s.name.clone().into());
            }
        }
    }
    view["mine"] = json!(mine);
    view["stock"] = json!(stock);
    if ask.own {
        let real = app.prices.path.is_some();
        view["owned"] = if real {
            inventory::owned(&app.inventory.view(&app.scan.found())).into()
        } else {
            json!([
                {"name":"BR-2 Shotgun","n":2,"place":"Levski","unread":0},
                {"name":"BR-2 Shotgun","n":1,"place":"Orison","unread":0},
                {"name":"Arclight Pistol","n":4,"place":"Levski","unread":0},
                {"name":"CF-447 Rhino Repeater","n":1,"place":"Levski","unread":1},
                {"name":"Demo Shirt","n":2,"place":"Levski","unread":0},
            ])
        };
        view["scanned"] = if real {
            app.scan.seen().into()
        } else {
            json!([{"name":"Weapons","seen":5,"pages":5},{"name":"Components","seen":1,"pages":9},{"name":"Tools","seen":0,"pages":0}])
        };
    }
    let mark = crate::fixed::mark(&view);
    if ask.seen.as_deref() == Some(&mark) {
        return StatusCode::NO_CONTENT.into_response();
    }
    view["mark"] = mark.into();
    // Ages count from this clock, since a tablet's own may be wrong.
    view["now"] = earnings::now().into();
    Json(view).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn good<'a>(t: &'a Table, name: &str) -> &'a Good {
        t.goods.iter().find(|g| g.name == name).unwrap()
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn reads_the_lists() {
        let now = 1_800_000_000_000;
        let t = sample(now);
        let rmc = good(&t, "Recycled Material Composite");
        assert_eq!((rmc.kind.as_str(), rmc.raw), ("salvage", false));
        let levski = rmc
            .offers
            .iter()
            .find(|o| t.places[o.place].name == "Levski")
            .unwrap();
        assert_eq!((levski.price, levski.stock, levski.takes), (6000, 3, 1596));
        assert_eq!(now - levski.at, 2 * 86_400_000);
        assert_eq!(t.places[levski.place].system, "Nyx");
        assert_eq!(t.places[levski.place].desk, "");
        assert!(t.places.iter().any(|p| p.desk == "Admin"));
        // Raw ore has its own desks and no demand.
        let ore = good(&t, "Gold (Ore)");
        assert_eq!((ore.kind.as_str(), ore.raw), ("ore", true));
        assert_eq!(ore.offers[0].stock, 0);
        assert_eq!(good(&t, "Golden Medmon").kind, "cargo");
        // Not sold there, or a place that is gone: no offer at all.
        assert!(!t.goods.iter().any(|g| g.name == "Bought Only"));
        assert!(!t.places.iter().any(|p| p.name == "Port Olisar"));
    }
    #[test]
    fn a_load_finds_its_buyers() {
        let now = 1_800_000_000_000;
        let market = Market::open(true, false);
        market.inner.lock().unwrap().table = Arc::new(sample(now));
        let v = market.buyers(&[("recycled material composite", 200_000), ("Unknown", 100)], now);
        let all = v.as_array().unwrap();
        let levski = all.iter().find(|b| b["place"] == "Levski").unwrap();
        // It takes 1,596 of the 2,000 SCU.
        assert_eq!((levski["pays"].as_i64(), levski["lines"][0]["scu"].as_f64()), (Some(1596 * 6000), Some(1596.)));
        assert!(all.windows(2).take(2).all(|w| w[0]["old"] == true || w[0]["pays"].as_i64() >= w[1]["pays"].as_i64() || w[1]["old"] == true));
        assert_eq!(market.buyers(&[], now), json!([]));
    }
    #[test]
    fn refuses_a_broken_answer() {
        let mut lists: Vec<Value> = serde_json::from_str(SAMPLE).unwrap();
        lists[2]["status"] = "requests_limit_reached".into();
        assert!(read(&lists, 1).is_err());
        lists[2] = json!({"status":"ok","data":[]});
        lists[3] = json!({"status":"ok","data":[]});
        assert!(read(&lists, 1).is_err());
        assert!(read(&lists[..2], 1).is_err());
    }
    #[test]
    fn keeps_the_old_list_when_a_download_fails() {
        let path = std::env::temp_dir().join(format!("dogleg-prices-{}.json", rand::random::<u64>()));
        let path = path.to_str().unwrap().to_owned();
        let now = 1_800_000_000_000;
        let market = Market::at(&path, true);
        assert!(market.claim(now));
        // One at a time.
        assert!(!market.claim(now));
        let table = Table {
            at: now,
            ..sample(now)
        };
        market.finish(Ok((table, false)));
        assert!(!market.claim(now + FRESH - 1));
        assert!(market.claim(now + FRESH));
        market.finish(Err(anyhow::anyhow!("offline")));
        assert_eq!(market.view()["failed"], true);
        assert_eq!(market.view()["at"], now);
        assert!(!market.claim(now + FRESH + AGAIN - 1));
        assert!(market.claim(now + FRESH + AGAIN));
        // A restart offline still has it, and switched off it never asks.
        let offline = Market::at(&path, false);
        assert_eq!(offline.view()["goods"], market.view()["goods"]);
        assert!(!offline.claim(now + 2 * FRESH));
        fs::write(&path, "{").unwrap();
        assert_eq!(Market::at(&path, true).view()["at"], 0);
        let _ = fs::remove_file(path);
    }
    #[test]
    fn unlocks_the_key() {
        let seal = |s: &str| {
            let mut b: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
            protect(&mut b, true).unwrap()
        };
        assert_eq!(unlock(seal(" made-up-key \r\n")).as_deref(), Some("made-up-key"));
        assert_eq!(unlock(seal("two words")), None);
        assert_eq!(unlock(seal("  ")), None);
        assert_eq!(unlock(b"not sealed".to_vec()), None);
    }
    #[test]
    #[ignore = "Downloads the real lists"]
    fn real_lists() {
        // A made-up key shows what a refused one does. The saved one is only
        // used, never printed.
        let key = match std::env::var("DOGLEG_KEY_FILE") {
            Ok(file) => Some(unlock(fs::read(file).unwrap()).expect("a readable key")),
            Err(_) => std::env::var("DOGLEG_BAD_KEY").ok(),
        };
        // This list needs a valid key. With one it asks for a user name (400),
        // without one it answers 403.
        let ask = |key: Option<&str>| fetch(&agent(), "user", key).unwrap().unwrap_err();
        println!("key check: {}", ask(key.as_deref()));
        let (t, refused) = download(key, earnings::now()).unwrap();
        println!("{} goods, {} places, {} sold in shops, key refused: {refused}", t.goods.len(), t.places.len(), t.shops.len());
        println!("{:?}", t.shops.iter().map(|(n, o)| (n, o.len())).collect::<Vec<_>>());
        for name in ["Recycled Material Composite", "Construction Materials", "Gold (Ore)"] {
            let g = good(&t, name);
            println!("{name}: {} offers, {}", g.offers.len(), g.kind);
        }
        println!("{} bytes", serde_json::to_vec(&t).unwrap().len());
        assert!(t.goods.len() > 100 && t.places.len() > 80);
    }
}
