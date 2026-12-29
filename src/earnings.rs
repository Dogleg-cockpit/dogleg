//! What a play session earned. The telemetry balance gives every change, the
//! game's own log gives sales, purchases and finished contracts, and the player
//! types yield and cargo. Kept encrypted on this PC. Nothing here reaches the game.
use crate::{
    App,
    control::Access,
    devices::protect,
    flight_totals::{Counter, Totals},
    jobs::{self, Craft},
    service::Watch,
};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    sync::{Arc, LazyLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

static COMMODITIES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(crate::tables::COMMODITIES).expect("valid commodity names")
});
static ORES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let table: Value = serde_json::from_str(crate::tables::MINING).expect("valid table");
    let rocks = table["rocks"].as_array().cloned().unwrap_or_default();
    rocks
        .iter()
        .filter_map(|r| r["name"].as_str().map(str::to_lowercase))
        .chain(GEMS.iter().map(|s| (*s).to_owned()))
        .collect()
});
const GEMS: [&str; 11] = [
    "hadanite", "dolivine", "aphorite", "janalite", "beradom", "glacosite", "feynmaline",
    "sadaryx", "carinite", "saldynium", "jaclium",
];
/// A pause longer than this ends a session. A crash and restart does not.
pub(crate) const BREAK: i64 = 30 * 60_000;
/// Longest step between two frames that still counts as time played.
const BEAT: i64 = 5_000;
/// Shortest session that gets an hourly figure.
const ENOUGH: i64 = 5 * 60_000;
/// The game removes a player after about this long without input. In ten old
/// logs the kick came 14.9 to 17.6 minutes after the player's last inventory or
/// shop action. That time is left out of the hourly
/// figures and stays in the time played. Zero counts it again.
const IDLE: i64 = 15 * 60_000;
const KEEP_SESSIONS: usize = 60;
const KEEP_FOR: i64 = 90 * 86_400_000;
const MOST_STEPS: usize = 4000;
const MOST_EVENTS: usize = 2000;
const MOST_LOADS: usize = 200;
/// The balance pays a salvage claim within this time. On LIVE it took half a
/// second.
const BOUGHT: i64 = 5_000;
/// A refinery order is paid as it begins, give or take this.
const BEGUN: i64 = 90_000;
/// The log gets this long to explain a cost before a ship takes it.
const SETTLE: i64 = 60_000;
/// "Refuel" is from before the two fuels were told apart (24 Dec).
const SERVICES: [&str; 6] =
    ["Hydrogen refuel", "Quantum refuel", "Refuel", "Repair", "Rearm", jobs::INSURANCE];
/// Every commodity's name.
pub fn commodities() -> impl Iterator<Item = &'static String> {
    COMMODITIES.values()
}
/// Marks an insurance claim in the game's log.
pub const CLAIM: &str = "[Notice] <Claim request sent> ";
/// How long the page asks what a cost was for.
const ASK: i64 = 3 * 86_400_000;
/// When the iPad hears of a cost. The log explains a purchase within moments,
/// and is read every two seconds.
const POPUP: i64 = 3_000;
/// Older ones wait behind the balance until the player opens them.
const POPUP_UNTIL: i64 = 60 * 60_000;
/// Income that goes to the ship flown last. Ore and salvage go by their job.
const FLOWN: [&str; 2] = ["Contracts", "Cargo sold"];
/// How long after a recorded flight its ship still counts as the last flown.
const AFTER: i64 = 12 * 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Commodities sold at a cargo or ore terminal.
    Cargo,
    /// Gear or ship parts sold at a shop.
    Item,
    Purchase,
    /// Raw ore sold to a refinery. The log gives no amount.
    #[serde(rename = "refine")]
    RawOre,
    /// A ship claimed on insurance. Kept with the jobs, not in a session.
    Claim,
    /// The game announced finished refinery orders.
    Ready,
    /// The terminal turned a sale down.
    Refused,
    /// A contract taken on, and a wreck the player broke up. Neither is saved
    /// here: the jobs keep what they need of them.
    Accepted,
    Wreck,
    Contract,
}
/// One line of the game log that can explain a balance change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at: i64,
    pub kind: Kind,
    pub amount: i64,
    pub count: i64,
    pub label: String,
    pub place: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Step {
    at: i64,
    delta: i64,
    /// The ship flown last at that moment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ship: Option<Craft>,
}
/// What one ship flew in a session.
#[derive(Clone, Serialize, Deserialize)]
struct Flown {
    ship: String,
    class: String,
    totals: Totals,
}
/// Yield or cargo the player typed.
#[derive(Clone, Serialize, Deserialize)]
struct Load {
    id: u64,
    at: i64,
    work: String,
    name: String,
    scu: f64,
    value: f64,
}
#[derive(Clone, Serialize, Deserialize)]
struct Session {
    start: i64,
    last: i64,
    played: i64,
    opening: i64,
    closing: i64,
    steps: Vec<Step>,
    events: Vec<Event>,
    loads: Vec<Load>,
    #[serde(default)]
    flights: Vec<Flown>,
    /// When the game removed the player for inactivity. None in a session
    /// saved before this was noted, until the old logs were read for it.
    #[serde(default)]
    idle: Option<Vec<i64>>,
}
#[derive(Default)]
struct Inner {
    sessions: Vec<Session>,
    dirty: bool,
    saved: Option<Instant>,
}
pub struct Ledger {
    path: Option<String>,
    inner: Mutex<Inner>,
    /// Kept in a file of its own. Never locked before `inner`.
    jobs: Mutex<jobs::Book>,
    watch: Mutex<Watch>,
    counter: Mutex<(String, Counter)>,
}
/// Read an encrypted file. One that cannot be read is set aside, not lost.
pub fn load<T: serde::de::DeserializeOwned + Default>(path: &str) -> T {
    let Some(mut bytes) = crate::store::read(path) else {
        return T::default();
    };
    protect(&mut bytes, false)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| {
            tracing::warn!("Earnings could not be read and were set aside");
            let _ = fs::rename(path, format!("{path}.unreadable-{}", now()));
            T::default()
        })
}
pub fn store(path: &str, mut text: Vec<u8>) -> std::io::Result<()> {
    let bytes = protect(&mut text, true).map_err(std::io::Error::other)?;
    crate::store::put(path, bytes)
}
fn beside(path: &str) -> String {
    path.replace("earnings", "jobs")
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}
/// "2026-12-21T14:56:52.939Z" as milliseconds since 1970.
pub fn stamp(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[10] != b'T' || !s.is_ascii() {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (year, month, day) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    // Days since 1970 in the Gregorian calendar, counted from March.
    let y = if month <= 2 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = y * 365 + y / 4 - y / 100 + y / 400 + of_year - 719_468;
    let ms = if b[19] == b'.' { n(20, 23).unwrap_or(0) } else { 0 };
    Some((((days * 24 + n(11, 13)?) * 60 + n(14, 16)?) * 60 + n(17, 19)?) * 1000 + ms)
}
fn field<'a>(row: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = row.split_once(&format!(" {key}["))?;
    Some(rest.split_once(']')?.0)
}
fn words(raw: &str) -> String {
    let plain = raw.strip_prefix("SCShop_").unwrap_or(raw).replace('_', " ");
    plain.chars().filter(|c| !c.is_control()).take(80).collect()
}
/// The sale or purchase this log line sends to a shop. The
/// line holds a player id, which is never read.
pub fn trade(at: &str, row: &str) -> Option<Event> {
    if row.contains("::RmToken_CommodityTransactionResponse> ") {
        let refused = row.contains(" type[Selling]") && !row.contains(" result[Success]");
        return refused.then_some(Event {
            at: stamp(at)?,
            kind: Kind::Refused,
            amount: 0,
            count: 1,
            label: String::new(),
            place: String::new(),
        });
    }
    let (_, rest) = row.split_once("[Notice] <CEntityComponent")?;
    let (_, rest) = rest.split_once("::")?;
    let (kind, commodity) = match rest.split_once('>')?.0 {
        "SendCommoditySellRequest" => (Kind::Cargo, true),
        "SendCommodityBuyRequest" => (Kind::Purchase, true),
        "SendShopSellRequest" => (Kind::Item, false),
        "SendShopBuyRequest" | "SendStandardItemBuyRequest" | "SendRentalRequest" => {
            (Kind::Purchase, false)
        }
        "OnRefineryRequest" => (Kind::RawOre, false),
        _ => return None,
    };
    if field(row, "currencyType").is_some_and(|c| c != "UEC") {
        return None;
    }
    let amount = ["amount", "client_price", "price"]
        .iter()
        .find_map(|k| field(row, k))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && (0. ..1e12).contains(v))
        .unwrap_or(0.)
        .round() as i64;
    if amount == 0 && kind != Kind::RawOre {
        return None;
    }
    let label = match kind {
        Kind::RawOre => "Raw ore".into(),
        _ if commodity => field(row, "resourceGUID")
            .and_then(|id| COMMODITIES.get(&id.to_ascii_lowercase()).cloned())
            .unwrap_or_else(|| "Unnamed commodity".into()),
        _ => field(row, "itemName")
            .map(|raw| crate::names::readable(raw).unwrap_or_else(|| words(raw)))
            .unwrap_or_else(|| "Item".into()),
    };
    Some(Event {
        at: stamp(at)?,
        kind,
        amount,
        count: field(row, "quantity")
            .and_then(|n| n.parse::<f64>().ok())
            .map_or(1, |n| (n as i64).max(1)),
        label,
        place: field(row, "shopName").map(words).unwrap_or_default(),
    })
}
/// An insurance claim. The line names the ship only by an id of its own.
pub fn claim(at: &str, row: &str) -> Option<Event> {
    let (_, rest) = row.split_once(CLAIM)?;
    let id = rest.split_once("for entitlement [")?.1.split_once(']')?.0;
    let id = id.rsplit(':').next()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    (!id.is_empty() && id.len() <= 64 && id.chars().all(plain)).then_some(Event {
        at: stamp(at)?,
        kind: Kind::Claim,
        amount: 0,
        count: 1,
        label: id.into(),
        place: String::new(),
    })
}
pub fn group(e: &Event) -> &'static str {
    match e.kind {
        Kind::Contract => "Contracts",
        Kind::Item => "Items sold",
        Kind::Purchase => "Purchases",
        Kind::RawOre => "Ore and minerals sold",
        // Neither ever explains a balance change.
        Kind::Ready | Kind::Refused | Kind::Claim | Kind::Accepted | Kind::Wreck => "Other income",
        Kind::Cargo => goods(&e.label),
    }
}
/// The group a commodity belongs to, by its name.
pub fn goods(label: &str) -> &'static str {
    let name = label.to_lowercase();
    // Construction Rubble, Pieces and Salvage are refined into the Materials.
    if name.contains("recycled material") || name.starts_with("construction ") {
        "Salvage sold"
    } else if name
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| ORES.iter().any(|o| o == w))
    {
        "Ore and minerals sold"
    } else {
        "Cargo sold"
    }
}
struct Row {
    at: i64,
    delta: i64,
    group: &'static str,
    label: String,
    place: String,
    /// How the change was explained: "amount", "time", "ship", "you" or nothing.
    basis: Option<&'static str>,
    /// When the log told of it and how many it was, for a purchase.
    told: Option<(i64, i64)>,
}
/// Something bought at a shop and paid, as the log and the balance agree.
#[derive(Clone, Debug, PartialEq)]
pub struct Bought {
    pub at: i64,
    pub n: i64,
    pub amount: i64,
    pub label: String,
    pub place: String,
}
/// Match every balance change to the log. An equal amount is proof enough. A
/// contract gives no payout in the log, so it can only match by time, and what
/// matches nothing stays unexplained.
fn explain(steps: &[Step], events: &[Event]) -> Vec<Row> {
    let mut used = vec![false; events.len()];
    let mut rows = vec![];
    for s in steps {
        let mut add = |e: Option<&Event>, delta: i64, basis| {
            rows.push(Row {
                at: s.at,
                delta,
                group: e.map_or(
                    if delta > 0 { "Other income" } else { "Other spending" },
                    group,
                ),
                label: e.map_or_else(String::new, |e| e.label.clone()),
                place: e.map_or_else(String::new, |e| e.place.clone()),
                basis,
                told: e.map(|e| (e.at, e.count)),
            })
        };
        let near = |e: &Event, before: i64, after: i64| {
            (s.at - before..=s.at + after).contains(&e.at)
        };
        let size = s.delta.abs();
        let open: Vec<usize> = (0..events.len())
            .filter(|i| !used[*i] && near(&events[*i], 90_000, 5_000))
            .filter(|i| match events[*i].kind {
                Kind::Cargo | Kind::Item => s.delta > 0,
                Kind::Purchase => s.delta < 0,
                _ => false,
            })
            .collect();
        // The log does not say whether a shop price is for one or for all.
        let costs = |e: &Event| {
            (e.amount - size).abs() <= 1
                || e.kind != Kind::Cargo && (e.amount.saturating_mul(e.count) - size).abs() <= 1
        };
        if let Some(i) = open.iter().copied().find(|i| costs(&events[*i])) {
            used[i] = true;
            add(Some(&events[i]), s.delta, Some("amount"));
            continue;
        }
        let total: i64 = open.iter().map(|i| events[*i].amount).sum();
        if open.len() > 1 && (total - size).abs() <= open.len() as i64 {
            let mut left = s.delta;
            for (n, i) in open.iter().enumerate() {
                used[*i] = true;
                let part = if n + 1 == open.len() {
                    left
                } else {
                    events[*i].amount * s.delta.signum()
                };
                left -= part;
                add(Some(&events[*i]), part, Some("amount"));
            }
            continue;
        }
        let closest = (0..events.len())
            .filter(|i| !used[*i] && s.delta > 0)
            .filter(|i| match events[*i].kind {
                Kind::Contract => near(&events[*i], 30_000, 10_000),
                Kind::RawOre => near(&events[*i], 15_000, 5_000),
                _ => false,
            })
            .min_by_key(|i| (events[*i].at - s.at).abs());
        if let Some(i) = closest {
            used[i] = true;
            add(Some(&events[i]), s.delta, Some("time"));
        } else {
            add(None, s.delta, None);
        }
    }
    rows
}

impl Session {
    fn new(at: i64, balance: i64) -> Self {
        Self {
            start: at,
            last: at,
            played: 0,
            opening: balance,
            closing: balance,
            steps: vec![],
            events: vec![],
            loads: vec![],
            flights: vec![],
            idle: Some(vec![]),
        }
    }
    /// Time in this session that ended in a kick for inactivity.
    fn idled(&self) -> i64 {
        let list = self.idle.iter().flatten();
        list.map(|at| (at - self.start).clamp(0, IDLE)).sum::<i64>().min(self.played)
    }
    fn active(&self) -> i64 {
        self.played - self.idled()
    }
    fn head(&self) -> Value {
        json!({"id":self.start,"start":self.start,"last":self.last,"played":self.played,"idle":self.idled(),
            "net":self.closing - self.opening})
    }
    fn fly(&mut self, class: &str, ship: &str, totals: &Totals) {
        if let Some(f) = self.flights.iter_mut().find(|f| f.class == class) {
            f.totals.add(totals);
        } else {
            self.flights.push(Flown {
                ship: ship.into(),
                class: class.into(),
                totals: totals.clone(),
            });
        }
    }
    /// The changes with what the log, the ship or the player says about them.
    fn rows(&self, spent: &[jobs::Spend]) -> Vec<Row> {
        let mut rows = explain(&self.steps, &self.events);
        for r in rows.iter_mut().filter(|r| r.basis.is_none() && r.delta < 0) {
            if let Some(s) = spent.iter().find(|s| s.at == r.at) {
                r.group = match s.used {
                    jobs::Use::Service if s.what == jobs::INSURANCE => "Insurance",
                    jobs::Use::Service => "Ship maintenance",
                    jobs::Use::Refinery => "Refinery fees",
                    jobs::Use::Other if s.what == jobs::RIGHTS => "Salvage claims",
                    jobs::Use::Other => "Other spending",
                };
                r.label = s.what.clone();
                r.place = s.ship.clone();
                r.basis = Some(if s.guess { "ship" } else { "you" });
            }
        }
        rows
    }
    fn report(&self, spent: &[jobs::Spend]) -> Value {
        let rows = self.rows(spent);
        let mut groups: BTreeMap<&str, (i64, usize)> = BTreeMap::new();
        let (mut earned, mut spent, mut explained) = (0, 0, 0);
        for r in &rows {
            let g = groups.entry(r.group).or_default();
            g.0 += r.delta;
            g.1 += 1;
            if r.delta > 0 {
                earned += r.delta;
                explained += if r.basis.is_some() { r.delta } else { 0 };
            } else {
                spent -= r.delta;
            }
        }
        let mut list: Vec<_> = groups.iter().collect();
        list.sort_by_key(|(_, (sum, _))| -sum);
        let hourly = |n: i64| {
            (self.active() >= ENOUGH).then(|| (n as f64 * 3_600_000. / self.active() as f64).round())
        };
        let mut out = self.head();
        let mut paid: Vec<&Row> = rows.iter().filter(|r| r.group == "Contracts").collect();
        let done = self.events.iter().filter(|e| e.kind == Kind::Contract).map(|e| {
            let n = paid.iter().position(|r| r.label == e.label);
            json!({"at":e.at,"title":e.label,"paid":n.map(|n| paid.remove(n).delta)})
        });
        let done: Vec<Value> = done.collect();
        let kind = |k: Kind| self.events.iter().filter(move |e| e.kind == k);
        out.as_object_mut().unwrap().extend(
            json!({
                "opening":self.opening,"closing":self.closing,
                "earned":earned,"spent":spent,"explained":explained,
                "perHour":hourly(earned),"netPerHour":hourly(earned - spent),
                "groups":list.iter().map(|(name,(sum,n))|json!({"name":name,"sum":sum,"count":n})).collect::<Vec<_>>(),
                "changes":rows.len(),
                "rows":rows.iter().rev().take(300).map(|r|json!({"at":r.at,"delta":r.delta,"group":r.group,"label":r.label,"place":r.place,"basis":r.basis})).collect::<Vec<_>>(),
                "contracts":done.len(),"done":done,"flights":self.flights,
                "ready":kind(Kind::Ready).map(|e|json!({"at":e.at,"label":e.label})).collect::<Vec<_>>(),
                "loads":self.loads,
            })
            .as_object()
            .unwrap()
            .clone(),
        );
        out
    }
}

/// How fast the player earns, for the savings goal.
pub struct Pace {
    pub balance: Option<i64>,
    /// aUEC for an hour of play, after costs but without shop purchases.
    pub hourly: Option<f64>,
    pub played: i64,
}
/// Play this recent counts for the pace, once there is this much of it.
const RECENT: i64 = 14 * 86_400_000;
const PACE: i64 = 3_600_000;

impl Ledger {
    /// Which ship each insurance claim was for, by the log.
    pub fn name_claims(&self, list: &[(i64, jobs::Craft)]) {
        let mut jobs = self.jobs.lock().unwrap();
        list.iter().for_each(|(at, craft)| jobs.name_claim(*at, craft));
    }
    /// The money behind each ship, newest first, and its insurance claims.
    pub fn by_ship(&self) -> (Vec<jobs::Entry>, Vec<(String, i64)>) {
        let jobs = self.jobs.lock().unwrap();
        (jobs.by_ship(), jobs.claims())
    }
    /// What was bought since then and paid, the oldest first.
    pub fn purchases(&self, from: i64) -> Vec<Bought> {
        let inner = self.inner.lock().unwrap();
        let mut list = vec![];
        for s in inner.sessions.iter().filter(|s| s.last >= from) {
            if !s.events.iter().any(|e| e.kind == Kind::Purchase && e.at >= from) {
                continue;
            }
            for r in explain(&s.steps, &s.events) {
                if let Some((at, n)) = r.told.filter(|t| t.0 >= from && r.group == "Purchases") {
                    list.push(Bought { at, n, amount: -r.delta, label: r.label, place: r.place });
                }
            }
        }
        list.sort_by_key(|b| b.at);
        list
    }
    /// Which ships the parts bought were for.
    pub fn parts(&self) -> Vec<jobs::Part> {
        self.jobs.lock().unwrap().parts.clone()
    }
    /// Note who one purchase was for. This replaces what was noted before.
    pub fn part(&self, at: i64, parts: Vec<jobs::Part>) {
        self.jobs.lock().unwrap().part(at, parts);
    }
    /// What each contract paid the last time, by its title.
    pub fn paid(&self) -> BTreeMap<String, Value> {
        let inner = self.inner.lock().unwrap();
        let jobs = self.jobs.lock().unwrap();
        let rows = inner.sessions.iter().flat_map(|s| s.rows(&jobs.spent));
        rows.filter(|r| r.group == "Contracts" && !r.label.is_empty() && r.delta > 0)
            .map(|r| (r.label, json!({"at":r.at,"paid":r.delta})))
            .collect()
    }
    /// Each payout of a contract: when the contract ended, its title and the sum.
    pub fn payouts(&self) -> Vec<(i64, String, i64)> {
        let inner = self.inner.lock().unwrap();
        let rows = inner.sessions.iter().flat_map(|s| explain(&s.steps, &s.events));
        rows.filter(|r| r.group == "Contracts" && r.delta > 0)
            .filter_map(|r| Some((r.told?.0, r.label, r.delta)))
            .collect()
    }
    pub fn pace(&self, at: i64) -> Pace {
        let inner = self.inner.lock().unwrap();
        let jobs = self.jobs.lock().unwrap();
        let (mut sum, mut played) = (0, 0);
        for s in inner.sessions.iter().filter(|s| at - s.last < RECENT) {
            // A ship or a rental bought once says nothing about the next hour.
            let rows = s.rows(&jobs.spent);
            sum += rows
                .iter()
                .filter(|r| r.group != "Purchases")
                .map(|r| r.delta)
                .sum::<i64>();
            played += s.active();
        }
        Pace {
            balance: inner.sessions.last().map(|s| s.closing),
            hourly: (played >= PACE).then(|| sum as f64 * 3_600_000. / played as f64),
            played,
        }
    }
    pub fn open(mock: bool) -> Self {
        if mock {
            let ledger = Self {
                path: None,
                inner: Mutex::new(Inner {
                    sessions: vec![sample(now())],
                    ..Default::default()
                }),
                jobs: Mutex::new(jobs::sample(now())),
                watch: Default::default(),
                counter: Default::default(),
            };
            ledger.credit(now(), true);
            return ledger;
        }
        Self::at(".local/earnings-live.dpapi".into())
    }
    fn at(path: String) -> Self {
        let mut sessions: Vec<Session> = load(&path);
        for e in sessions.iter_mut().flat_map(|s| &mut s.events) {
            if e.kind == Kind::RawOre {
                e.label = "Raw ore".into();
            }
        }
        let mut book: jobs::Book = load(&beside(&path));
        let old = book.upgrade();
        book.stow();
        let ledger = Self {
            inner: Mutex::new(Inner {
                sessions,
                ..Default::default()
            }),
            jobs: Mutex::new(book),
            watch: Default::default(),
            counter: Default::default(),
            path: Some(path),
        };
        if old {
            ledger.settle(now(), 86_400_000);
        }
        ledger
    }
    /// One telemetry frame. `playing` is false in menus and while loading.
    pub fn observe(&self, balance: Option<i64>, playing: bool, at: i64) {
        let Some(balance) = balance.filter(|_| playing) else {
            return;
        };
        let mut inner = self.inner.lock().unwrap();
        let fresh = inner
            .sessions
            .last()
            .is_none_or(|s| at - s.last > BREAK || at < s.start);
        if fresh {
            // A look at the game that earned nothing is no session.
            if inner
                .sessions
                .last()
                .is_some_and(|s| s.played < ENOUGH && s.steps.is_empty() && s.loads.is_empty())
            {
                inner.sessions.pop();
            }
            inner.sessions.push(Session::new(at, balance));
            inner.sessions.retain(|s| at - s.last <= KEEP_FOR);
            let extra = inner.sessions.len().saturating_sub(KEEP_SESSIONS);
            inner.sessions.drain(..extra);
            inner.dirty = true;
        }
        let Some(s) = inner.sessions.last_mut() else {
            return;
        };
        let gap = at - s.last;
        if (0..=BEAT).contains(&gap) {
            s.played += gap;
        }
        s.last = s.last.max(at);
        let delta = balance - s.closing;
        if delta != 0 {
            s.closing = balance;
            if s.steps.len() < MOST_STEPS {
                let ship = self.jobs.lock().unwrap().flown.clone();
                s.steps.push(Step { at, delta, ship });
            } else if let Some(last) = s.steps.last_mut() {
                last.delta += delta;
            }
            inner.dirty = true;
        }
    }
    /// The seat mode of one telemetry frame, as time spent on a job.
    pub fn work(&self, operator: Option<i64>, playing: bool, at: i64) {
        let mut jobs = self.jobs.lock().unwrap();
        jobs.tick(playing, at);
        jobs.beat(jobs::Work::of(operator), at);
    }
    /// The state of the ship in one telemetry frame.
    pub fn ship(&self, d: &Value, seq: u64, at: i64) {
        self.watch.lock().unwrap().observe(d, at);
        let (class, name) = (d["vehicleClass"].as_str(), d["ship"].as_str());
        let (Some(class), Some(name)) = (class.filter(|c| !c.is_empty()), name) else {
            return;
        };
        if d["role"] != 1 || !matches!(d["vehicleType"].as_i64(), Some(1..=3)) {
            return;
        }
        {
            let mut jobs = self.jobs.lock().unwrap();
            jobs.fly(class, name, at);
            // "Nyx System / Delamar / Levski"
            let place = d["location"].as_str().and_then(|l| l.rsplit(" / ").next()).unwrap_or_default();
            jobs.land(class, d["landed"].as_bool(), place, at);
        }
        let flown = {
            let mut counter = self.counter.lock().unwrap();
            if counter.0 != class {
                *counter = (class.into(), Default::default());
            }
            let v = json!({"role":1,"vehicleType":d["vehicleType"],"seq":seq,"landed":d["landed"],
                "quantum":d["jumpState"],"speed":d["speed"]});
            counter.1.observe(&v, at.max(0) as u64);
            let next = counter.1.continuation();
            std::mem::replace(&mut counter.1, next).totals
        };
        if flown != Totals::default()
            && let Some(s) = self.inner.lock().unwrap().sessions.last_mut()
            && at - s.last <= BREAK
        {
            s.fly(class, name, &flown);
        }
    }
    /// Give each contract payout and cargo sale to its ship. The log gets a
    /// moment to explain a change first.
    fn credit(&self, at: i64, all: bool) {
        let inner = self.inner.lock().unwrap();
        let mut jobs = self.jobs.lock().unwrap();
        let skip = if all { 0 } else { inner.sessions.len().saturating_sub(1) };
        for s in inner.sessions.iter().skip(skip) {
            let list = explain(&s.steps, &s.events)
                .into_iter()
                .filter(|r| r.delta > 0 && r.basis.is_some() && FLOWN.contains(&r.group))
                .filter(|r| at - r.at > SETTLE)
                .map(|r| {
                    let ship = s.steps.iter().find(|x| x.at == r.at).and_then(|x| x.ship.clone());
                    (r.at, r.delta, r.group, r.label, ship)
                });
            jobs.pay(list.collect());
        }
    }
    /// Fill in what was not noted before, from the flights still recorded.
    fn recall(&self, list: &Value) {
        struct Trip {
            from: i64,
            to: i64,
            craft: Craft,
            totals: Totals,
        }
        let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        let trips: Vec<Trip> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let from = r["start"].as_i64()?;
                Some(Trip {
                    from,
                    to: from + r["duration"].as_i64()?,
                    craft: Craft { class: text(&r["class"])?, ship: text(&r["ship"])? },
                    totals: serde_json::from_value(r["stats"].clone()).unwrap_or_default(),
                })
            })
            .collect();
        let last = |at: i64, reach: i64| {
            let before = trips.iter().filter(|t| t.from <= at && at - t.to <= reach);
            before.max_by_key(|t| t.from).map(|t| t.craft.clone())
        };
        let mut inner = self.inner.lock().unwrap();
        for s in &mut inner.sessions {
            for step in s.steps.iter_mut().filter(|x| x.ship.is_none()) {
                step.ship = last(step.at, AFTER);
            }
            if s.flights.is_empty() {
                let range = s.start - 60_000..=s.last;
                for t in trips.iter().filter(|t| t.totals.segments > 0 && range.contains(&t.from)) {
                    s.fly(&t.craft.class, &t.craft.ship, &t.totals);
                }
            }
        }
        inner.dirty = true;
        self.jobs.lock().unwrap().recall(|at| last(at, 60_000));
    }
    /// Where the jobs left off in the game's log.
    pub fn since(&self) -> i64 {
        self.jobs.lock().unwrap().since(now())
    }
    pub fn record(&self, events: &[Event]) {
        self.jobs.lock().unwrap().record(events);
    }
    /// Give the jobs what the balance shows about their latest sales, and a
    /// ship the cost of its service.
    fn settle(&self, at: i64, within: i64) {
        let inner = self.inner.lock().unwrap();
        let mut jobs = self.jobs.lock().unwrap();
        let mut watch = self.watch.lock().unwrap();
        let due = watch.visits.iter().any(|v| at - v.to > SETTLE);
        jobs.sweep(at);
        // A salvage claim is paid as the contract is taken on.
        for moment in jobs.rights() {
            let paid = moment - 1_000..=moment + BOUGHT;
            let mut cost = None;
            for s in inner.sessions.iter().filter(|s| (s.start..=s.last).contains(&moment)) {
                let rows = s.rows(&jobs.spent).into_iter().filter(|r| r.delta < 0 && paid.contains(&r.at));
                // The player had no better answer for one before.
                let open = rows.filter(|r| r.basis.is_none() || r.basis == Some("you") && r.label == jobs::ELSE);
                cost = open.min_by_key(|r| (r.at - moment).abs()).map(|r| (r.at, -r.delta));
            }
            if cost.is_some() || at - moment > SETTLE {
                jobs.close_right(moment, cost);
            }
        }
        let claims = jobs.claimed();
        if !due && claims.is_empty() && !jobs.unsettled(at - within) {
            return;
        }
        let Some(session) = inner.sessions.last() else {
            return;
        };
        let rows = session.rows(&jobs.spent);
        for r in rows.iter().filter(|r| r.basis.is_some() && at - r.at < within + 5 * 60_000) {
            jobs.settle(r.at, r.delta, &r.label);
        }
        // The log has each insurance claim. The drop beside it is its price.
        for (moment, craft) in claims {
            let open = rows.iter().filter(|r| r.basis.is_none() && r.delta < 0);
            let cost = open
                .filter(|r| jobs.claim(r.at).is_some_and(|c| c.at == moment))
                .min_by_key(|r| (r.at - moment).abs());
            if let Some(r) = cost {
                jobs.spend(jobs::Spend {
                    at: r.at,
                    amount: -r.delta,
                    used: jobs::Use::Service,
                    what: jobs::INSURANCE.into(),
                    ship: craft.ship,
                    class: craft.class,
                    job: None,
                    guess: true,
                });
            } else if at - moment <= SETTLE {
                continue;
            }
            jobs.close_claim(moment);
        }
        for v in std::mem::take(&mut watch.visits) {
            if at - v.to <= SETTLE {
                watch.visits.push(v);
                continue;
            }
            let time = v.from - 60_000..=v.to + 60_000;
            let mut open = rows
                .iter()
                .filter(|r| r.basis.is_none() && r.delta < 0 && time.contains(&r.at) && jobs.claim(r.at).is_none())
                .collect::<Vec<_>>()
                .into_iter();
            // Two costs in that time could each be something else. A refinery
            // fee leaves no trace either. The player says which is which.
            let (first, second) = (open.next(), open.next());
            if first.is_none() {
                // One payment can cover all three. The tank shows its part only
                // when the engines start, long after the hull did.
                jobs.also(&v.class, time, &v.what);
            } else if let (Some(r), None) = (first, second) {
                jobs.spend(jobs::Spend {
                    at: r.at,
                    amount: -r.delta,
                    used: jobs::Use::Service,
                    what: v.what.join(", "),
                    ship: v.ship,
                    class: v.class,
                    job: None,
                    guess: true,
                });
            }
        }
    }
    /// What the player says a balance drop was for.
    fn tag(&self, tag: Tag, ship: Option<(String, String)>) -> Result<(), StatusCode> {
        let inner = self.inner.lock().unwrap();
        let mut jobs = self.jobs.lock().unwrap();
        let Some(used) = tag.used else {
            return jobs.unspend(tag.at).then_some(()).ok_or(StatusCode::NOT_FOUND);
        };
        let rows = inner.sessions.iter().flat_map(|s| explain(&s.steps, &s.events));
        let row = rows
            .filter(|r| r.at == tag.at && r.delta < 0 && r.basis.is_none())
            .last()
            .ok_or(StatusCode::NOT_FOUND)?;
        let (what, ship, job) = match used {
            jobs::Use::Service if tag.what.is_empty() => ("Refuel, repair or rearm".into(), ship, None),
            // One payment can cover all three.
            jobs::Use::Service => {
                // A claim is paid on its own, at the terminal.
                let claim = tag.what.iter().any(|w| w == jobs::INSURANCE);
                if claim && tag.what.len() > 1
                    || tag.what.iter().any(|w| !SERVICES.contains(&w.as_str()))
                {
                    return Err(StatusCode::BAD_REQUEST);
                }
                let what = SERVICES.into_iter().filter(|s| tag.what.iter().any(|w| w == s));
                (what.collect::<Vec<_>>().join(", "), ship, None)
            }
            jobs::Use::Refinery => ("Refinery fee".into(), None, tag.job),
            jobs::Use::Other => (jobs::ELSE.into(), None, None),
        };
        if used == jobs::Use::Service && ship.is_none()
            || job.is_some_and(|id| !jobs.has(id))
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        let (ship, class) = ship.unwrap_or_default();
        jobs.spend(jobs::Spend {
            at: tag.at,
            amount: -row.delta,
            used,
            what,
            ship,
            class,
            job,
            guess: false,
        });
        Ok(())
    }
    /// An order seen running at a refinery. A payment nobody explained yet, just
    /// as the order began, was for it.
    pub fn refining(&self, batch: jobs::Batch) {
        let inner = self.inner.lock().unwrap();
        let mut jobs = self.jobs.lock().unwrap();
        // Early on the time it began is known to the minute.
        if let Some(start) = batch.start.filter(|_| batch.slack <= BEGUN) {
            let rows = inner.sessions.iter().flat_map(|s| s.rows(&jobs.spent));
            let near = rows.filter(|r| r.basis.is_none() && r.delta < 0 && (r.at - start).abs() <= BEGUN);
            let near: Vec<_> = near.filter(|r| jobs.claim(r.at).is_none()).map(|r| (r.at, -r.delta)).collect();
            if let ([(at, amount)], false) = (near.as_slice(), jobs.paid(&batch)) {
                let job = jobs.unrefined(*at);
                jobs.spend(jobs::Spend {
                    at: *at,
                    amount: *amount,
                    used: jobs::Use::Refinery,
                    what: "Refinery fee".into(),
                    ship: String::new(),
                    class: String::new(),
                    job,
                    guess: true,
                });
            }
        }
        jobs.refining(batch);
    }
    /// Goods not sold yet, by where they are.
    pub fn stock(&self, at: i64) -> Value {
        self.jobs.lock().unwrap().stock(at)
    }
    /// One step the player says about them.
    pub fn restock(&self, step: impl FnOnce(&mut jobs::Book) -> Result<(), StatusCode>) -> Result<(), StatusCode> {
        step(&mut self.jobs.lock().unwrap())?;
        self.save().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
    }
    /// Refineries with a finished order whose goods were not sold yet.
    pub fn collect(&self) -> Value {
        let jobs = self.jobs.lock().unwrap().view(now());
        let open = jobs.as_array().into_iter().flatten().filter(|j| j["stage"] == "collect");
        open.flat_map(|j| j["ready"].as_array().cloned().unwrap_or_default()).collect()
    }
    /// Recent balance drops nobody has explained, newest first.
    fn open_costs(&self, at: i64) -> Vec<Value> {
        let inner = self.inner.lock().unwrap();
        let jobs = self.jobs.lock().unwrap();
        // A service is paid from the pilot's seat, or right after leaving it. So
        // the ship flown last is the one to offer.
        let mut list: Vec<_> = inner
            .sessions
            .iter()
            .filter(|s| at - s.last < ASK || jobs.again.iter().any(|x| (s.start..=s.last).contains(x)))
            .flat_map(|s| {
                let open = s.rows(&jobs.spent).into_iter().filter(|r| r.basis.is_none() && r.delta < 0);
                let open = open.filter(|r| at - s.last < ASK || jobs.again.contains(&r.at));
                open.map(|r| {
                    let n = s.steps.iter().position(|x| x.at == r.at);
                    let ship = n.and_then(|n| s.steps[n].ship.clone());
                    let Some(claim) = jobs.claim(r.at) else {
                        return (r.at, -r.delta, ship, false);
                    };
                    // A claimed ship is often not the one flown last. Failing
                    // all else, it is the new one at the next payment.
                    let next = n.and_then(|n| s.steps.get(n + 1)).filter(|x| x.at - r.at <= 10 * 60_000);
                    let next = next.and_then(|x| x.ship.clone()).filter(|c| Some(c) != ship.as_ref());
                    (r.at, -r.delta, claim.ship.clone().or(next), true)
                })
            })
            .collect();
        list.sort_by_key(|(at, ..)| -at);
        list.truncate(20);
        list.iter()
            .map(|(at, amount, craft, claim)| {
                let (ship, class) = craft.as_ref().map_or(("", ""), |c| (&c.ship, &c.class));
                json!({"at":at,"amount":amount,"ship":ship,"class":class,"claim":claim})
            })
            .collect()
    }
    /// Everything the current log holds. Only what falls in the running
    /// session is kept, once.
    pub fn merge(&self, events: &[Event]) {
        self.record(events);
        self.explainable(events);
        self.settle(now(), 10 * 60_000);
    }
    /// Where the search for kicks in old logs starts, if one is still due.
    pub fn unread(&self) -> Option<i64> {
        let inner = self.inner.lock().unwrap();
        inner.sessions.iter().filter(|s| s.idle.is_none()).map(|s| s.start).min()
    }
    /// Note when the game removed the player for inactivity. `all` says that
    /// the old logs were read, so no session waits for them any more.
    pub fn kicked(&self, kicks: &[i64], all: bool) {
        let inner = &mut *self.inner.lock().unwrap();
        for s in &mut inner.sessions {
            if s.idle.is_none() && all {
                s.idle = Some(vec![]);
                inner.dirty = true;
            }
            let range = s.start..=s.last + 60_000;
            let Some(idle) = &mut s.idle else { continue };
            for at in kicks.iter().filter(|at| range.contains(at)) {
                if !idle.contains(at) {
                    idle.push(*at);
                    inner.dirty = true;
                }
            }
        }
    }
    fn explainable(&self, events: &[Event]) {
        let mut inner = self.inner.lock().unwrap();
        let Some(s) = inner.sessions.last_mut() else {
            return;
        };
        let range = s.start - 90_000..=s.last + 60_000;
        let before = s.events.len();
        for e in events.iter().filter(|e| range.contains(&e.at) && !matches!(e.kind, Kind::Refused | Kind::Claim | Kind::Accepted | Kind::Wreck)) {
            if s.events.len() < MOST_EVENTS && !s.events.contains(e) {
                s.events.push(e.clone());
            }
        }
        if s.events.len() != before {
            s.events.sort_by_key(|e| e.at);
            inner.dirty = true;
        }
    }
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        // One save at a time. The timer and a request both get here, and two
        // at once would write the same temporary file.
        static SAVING: Mutex<()> = Mutex::new(());
        let _one = SAVING.lock().unwrap();
        // The write waits for the disk. A frame of the game that wants the
        // book meanwhile must not wait with it.
        let jobs = {
            let mut book = self.jobs.lock().unwrap();
            let text = book.dirty.then(|| serde_json::to_vec(&*book)).transpose()?;
            book.dirty = false;
            text
        };
        if let Some(text) = jobs {
            store(&beside(path), text).inspect_err(|_| self.jobs.lock().unwrap().dirty = true)?;
        }
        let mut inner = self.inner.lock().unwrap();
        // Time played alone is worth a write once a minute.
        if !inner.dirty
            && inner
                .saved
                .is_some_and(|at| at.elapsed() < Duration::from_secs(60))
        {
            return Ok(());
        }
        let text = serde_json::to_vec(&inner.sessions)?;
        inner.dirty = false;
        inner.saved = Some(Instant::now());
        drop(inner);
        store(path, text).inspect_err(|_| self.inner.lock().unwrap().dirty = true)
    }
    /// When the last play session began, and whether it still goes on.
    pub fn latest(&self, at: i64) -> Option<(i64, bool)> {
        let inner = self.inner.lock().unwrap();
        inner.sessions.last().map(|s| (s.start, at - s.last <= BREAK))
    }
    /// Names of the commodities sold in the kept sessions, the latest first.
    pub fn lately(&self) -> Vec<String> {
        let inner = self.inner.lock().unwrap();
        let mut names: Vec<String> = vec![];
        let events = inner.sessions.iter().rev().flat_map(|s| s.events.iter().rev());
        for e in events.filter(|e| e.kind == Kind::Cargo) {
            if !names.contains(&e.label) {
                names.push(e.label.clone());
            }
        }
        names.truncate(30);
        names
    }
    /// What a shop last paid for each item sold on its own. For several at
    /// once, the log does not say whether the price is for one or for all.
    pub fn gear(&self) -> Vec<Value> {
        let inner = self.inner.lock().unwrap();
        let mut seen = HashSet::new();
        let events = inner.sessions.iter().rev().flat_map(|s| s.events.iter().rev());
        events
            .filter(|e| e.kind == Kind::Item && e.count == 1 && seen.insert(e.label.clone()))
            .take(200)
            .map(|e| json!({"name":e.label,"price":e.amount,"place":e.place,"at":e.at}))
            .collect()
    }
    pub fn view(&self, id: Option<i64>) -> Value {
        let inner = self.inner.lock().unwrap();
        let jobs = self.jobs.lock().unwrap();
        let chosen = match id {
            Some(id) => inner.sessions.iter().find(|s| s.start == id),
            None => inner.sessions.last(),
        };
        json!({
            "sessions":inner.sessions.iter().rev().map(Session::head).collect::<Vec<_>>(),
            "session":chosen.map(|s|s.report(&jobs.spent)),
        })
    }
    fn edit(&self, edit: Edit) -> Result<Option<i64>, StatusCode> {
        let mut inner = self.inner.lock().unwrap();
        let shown = match edit {
            Edit::Add { session, loads } => {
                let s = match session {
                    Some(id) => inner.sessions.iter_mut().find(|s| s.start == id),
                    None => inner.sessions.last_mut(),
                }
                .ok_or(StatusCode::NOT_FOUND)?;
                if loads.is_empty() || s.loads.len() + loads.len() > MOST_LOADS {
                    return Err(StatusCode::CONFLICT);
                }
                let mut next = s.loads.iter().map(|l| l.id).max().unwrap_or(0);
                let mut ready = vec![];
                for l in loads {
                    let name = l.name.split_whitespace().collect::<Vec<_>>().join(" ");
                    if name.is_empty()
                        || name.chars().count() > 80
                        || name.chars().any(char::is_control)
                        || !["Mining", "Salvage", "Hauling"].contains(&l.work.as_str())
                        || !(l.scu > 0. && l.scu <= 1e6)
                        || !(0. ..=1e12).contains(&l.value)
                    {
                        return Err(StatusCode::BAD_REQUEST);
                    }
                    next += 1;
                    ready.push(Load {
                        id: next,
                        at: now(),
                        work: l.work,
                        name,
                        scu: l.scu,
                        value: l.value,
                    });
                }
                s.loads.extend(ready);
                Some(s.start)
            }
            Edit::Remove { session, id } => {
                let s = inner
                    .sessions
                    .iter_mut()
                    .find(|s| s.start == session)
                    .ok_or(StatusCode::NOT_FOUND)?;
                s.loads.retain(|l| l.id != id);
                Some(session)
            }
            Edit::Delete { session } => {
                // Its payouts go with it.
                if let Some(s) = inner.sessions.iter().find(|s| s.start == session) {
                    let mut jobs = self.jobs.lock().unwrap();
                    jobs.takes.retain(|t| !(s.start..=s.last).contains(&t.at));
                    jobs.dirty = true;
                }
                inner.sessions.retain(|s| s.start != session);
                None
            }
        };
        inner.dirty = true;
        drop(inner);
        self.save().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok(shown)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Typed {
    work: String,
    name: String,
    scu: f64,
    #[serde(default)]
    value: f64,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    Add {
        session: Option<i64>,
        loads: Vec<Typed>,
    },
    Remove {
        session: i64,
        id: u64,
    },
    Delete {
        session: i64,
    },
}
#[derive(Deserialize)]
pub struct Pick {
    pub session: Option<i64>,
}
/// The ships to choose from: the Hangar's, and any with money behind it.
fn ships(app: &App) -> Vec<(String, String)> {
    let mut all = app.hangar.models();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let mut more = app.feed.earnings.jobs.lock().unwrap().ships();
    let open = app.feed.earnings.open_costs(now());
    more.extend(open.iter().map(|c| (text(&c["ship"]), text(&c["class"]))));
    for (ship, class) in more {
        if !class.is_empty() && !all.iter().any(|(_, c)| *c == class) {
            all.push((ship, class));
        }
    }
    all
}
fn answer(app: &Arc<App>, id: Option<i64>) -> Json<Value> {
    app.feed.earnings.credit(now(), false);
    let mut out = app.feed.earnings.view(id);
    out["timers"] = app.mining.view();
    out["open"] = json!(app.feed.earnings.open_costs(now()));
    out["ships"] = json!(ships(app));
    let jobs = app.feed.earnings.jobs.lock().unwrap();
    let mut runs = jobs.view(now());
    let wrecks = runs.as_array_mut().into_iter().flatten().filter_map(|j| j["wrecks"].as_array_mut());
    for w in wrecks.flatten() {
        w["ship"] = json!(crate::incidents::ship(app, w["class"].as_str().unwrap_or_default()));
    }
    out["jobs"] = runs;
    out["refining"] = json!(jobs.loose(now()));
    out["spent"] = json!(jobs.spent);
    out["takes"] = json!(jobs.takes);
    out["parts"] = json!(jobs.parts);
    drop(jobs);
    Json(out)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tag {
    at: i64,
    /// Nothing takes an answer back.
    #[serde(default, rename = "for")]
    used: Option<jobs::Use>,
    #[serde(default)]
    class: String,
    /// Which of the services the ship got.
    #[serde(default)]
    what: Vec<String>,
    #[serde(default)]
    job: Option<u64>,
}
/// Whether the iPad hears of a cost of this age, and whether it comes up by
/// itself there. It is never told of one before it may come up. Otherwise the
/// count beside the balance is there first, and looks like all there is.
fn pops(age: i64) -> Option<bool> {
    (age >= POPUP).then_some(age < POPUP_UNTIL)
}
/// Only the questions, for the iPad: what was this payment for?
pub async fn asked(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let at = now();
    let mut open = app.feed.earnings.open_costs(at);
    open.retain_mut(|c| {
        let ask = pops(at - c["at"].as_i64().unwrap_or_default());
        c["ask"] = json!(ask);
        ask.is_some()
    });
    // The choices matter only while something is asked.
    if open.is_empty() {
        return Ok(Json(json!({"open":[],"ships":[],"jobs":[]})));
    }
    let jobs = app.feed.earnings.jobs.lock().unwrap().view(at);
    let runs = jobs.as_array().into_iter().flatten().filter(|j| j["done"].is_null());
    let jobs: Vec<_> = runs.map(|j| json!({"id":j["id"],"work":j["work"],"start":j["start"]})).collect();
    Ok(Json(json!({"open":open,"ships":ships(&app),"jobs":jobs})))
}
/// Say what a cost was for.
pub async fn spending(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(tag): Json<Tag>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let ship = ships(&app).into_iter().find(|(_, class)| *class == tag.class);
    app.feed.earnings.tag(tag, ship)?;
    app.feed
        .earnings
        .save()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(answer(&app, None))
}
/// Confirm or correct a job.
pub async fn job(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<jobs::Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if let jobs::Edit::Ship { job, take, class } = edit {
        let known = ships(&app).into_iter().find(|(_, c)| *c == class);
        let ship = match known {
            Some((ship, _)) => ship,
            None if class.is_empty() => String::new(),
            None => return Err(StatusCode::BAD_REQUEST),
        };
        let craft = Craft { class, ship };
        if !app.feed.earnings.jobs.lock().unwrap().assign(job, take, craft) {
            return Err(StatusCode::NOT_FOUND);
        }
    } else {
        app.feed.earnings.jobs.lock().unwrap().edit(edit, now())?;
    }
    app.feed
        .earnings
        .save()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(answer(&app, None))
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(pick): Query<Pick>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(answer(&app, pick.session))
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let shown = app.feed.earnings.edit(edit)?;
    Ok(answer(&app, shown))
}
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    tokio::spawn(async move {
        let list = crate::recorder::Request { op: "list".into(), id: None };
        if let Some(recorder) = &app.feed.recorder
            && let Ok(seen) = recorder.ask(list).await
        {
            app.feed.earnings.recall(&seen["sessions"]);
        }
        app.feed.earnings.credit(now(), true);
        for turn in 1u32.. {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let state = app.clone();
            let saved = tokio::task::spawn_blocking(move || {
                if turn.is_multiple_of(12) {
                    state.feed.earnings.credit(now(), false);
                    if let Err(e) = state.feed.check.save() {
                        tracing::warn!(error=%e, "Pre-flight readings not saved");
                    }
                }
                state.feed.earnings.save()
            })
            .await;
            if let Ok(Err(e)) = saved {
                tracing::warn!(error=%e, "Earnings not saved");
            }
        }
    });
}
/// The session the simulator shows. Every figure is made up.
fn sample(end: i64) -> Session {
    let start = end - 2 * 3_600_000;
    let at = |minute: i64| start + minute * 60_000;
    let event = |minute, kind, amount, label: &str, place: &str| Event {
        at: at(minute) - 1500,
        kind,
        amount,
        count: 1,
        label: label.into(),
        place: place.into(),
    };
    let steps = [
        (12, 45_000),
        (31, -8_400),
        (33, 937),
        (58, 126_500),
        (59, 81_624),
        (75, -28_116),
        (96, 52_000),
        (110, 10_000),
    ]
    .map(|(m, delta)| Step {
        at: at(m),
        delta,
        ship: Some(Craft {
            class: "RSI_Aurora_Mk2".into(),
            ship: "Aurora Mk II".into(),
        }),
    });
    Session {
        start,
        last: end,
        played: 2 * 3_600_000,
        idle: Some(vec![]),
        opening: 1_000_000,
        closing: 1_000_000 + steps.iter().map(|s| s.delta).sum::<i64>(),
        steps: steps.into(),
        events: vec![
            event(12, Kind::Contract, 0, "Recover Personal Data", ""),
            event(33, Kind::RawOre, 0, "Raw ore", "Levski Refinery OreSales"),
            event(44, Kind::Ready, 0, "1 at Levski", ""),
            event(58, Kind::Cargo, 126_500, "Recycled Material Composite", "Levski CargoOffice"),
            event(59, Kind::Cargo, 81_624, "Taranite", "Levski CargoOffice"),
            event(75, Kind::Purchase, 28_116, "Mantis GT-220 Gatling", "Centermass"),
            event(96, Kind::Contract, 0, "Deliver supplies to Port Tressler", ""),
        ],
        loads: vec![Load {
            id: 1,
            at: at(20),
            work: "Mining".into(),
            name: "Taranite".into(),
            scu: 12.,
            value: 80_000.,
        }],
        flights: vec![
            Flown {
                ship: "Aurora Mk II".into(),
                class: "RSI_Aurora_Mk2".into(),
                totals: Totals {
                    segments: 4,
                    airborne: 41 * 60_000,
                    takeoffs: 3,
                    landings: 3,
                    jumps: 2,
                    measured: 41 * 60_000,
                    meters: 612_000.,
                },
            },
            Flown {
                ship: "Prospector".into(),
                class: "MISC_Prospector".into(),
                totals: Totals {
                    segments: 2,
                    airborne: 52 * 60_000,
                    takeoffs: 1,
                    landings: 1,
                    jumps: 0,
                    measured: 52 * 60_000,
                    meters: 148_000.,
                },
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SALE: &str = "<2026-12-21T14:54:24.454Z> [Notice] <CEntityComponentCommodityUIProvider::SendCommoditySellRequest> Sending SShopCommoditySellRequest - playerId[1] shopId[2] shopName[SCShop_Levski_CargoOffice_Commodities] kioskId[3] amount[81624.000000] resourceGUID[06cafea0-49fe-4dce-b0f0-dc583316c66d] autoLoading[0] quantity[3] transactionMode[ResourceContainer] Cargo Box Data:  [boxSize[1] | unitAmount[3]] [Team_CoreGameplayFeatures][Shops][UI]";
    fn event(at: i64, kind: Kind, amount: i64, label: &str) -> Event {
        Event {
            at,
            kind,
            amount,
            count: 1,
            label: label.into(),
            place: String::new(),
        }
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn log_lines() {
        let at = "2026-12-21T14:54:24.454Z";
        let e = trade(at, SALE).unwrap();
        assert_eq!((e.kind, e.amount, e.count), (Kind::Cargo, 81_624, 3));
        assert_eq!(e.label, "Taranite");
        assert_eq!(e.place, "Levski CargoOffice Commodities");
        assert_eq!(group(&e), "Ore and minerals sold");
        assert_eq!(e.at, 1_797_864_864_454);
        assert_eq!(stamp("2024-02-29T00:00:00Z"), Some(1_709_164_800_000));
        assert_eq!(stamp("yesterday"), None);
        let shop = "x [Notice] <CEntityComponentShopUIProvider::SendShopBuyRequest> Sending SShopBuyRequest - playerId[1] shopId[2] shopName[SCShop_OmegaPro_NewBabbage] kioskId[3] client_price[484000.000000] itemClassGUID[c7] itemName[no_such_item] quantity[2]  [Team]";
        let e = trade(at, shop).unwrap();
        assert_eq!((e.kind, e.amount, e.count), (Kind::Purchase, 484_000, 2));
        // Another currency, a free rental and other shop lines say nothing here.
        assert!(trade(at, &shop.replace(" quantity[2]", " quantity[2] currencyType[REC]")).is_none());
        assert!(trade(at, &shop.replace("484000", "0")).is_none());
        assert!(trade(at, &shop.replace("SendShopBuyRequest>", "RmShopFlowResponse>")).is_none());
        let no = "x [Error] <CEntityComponentCommodityUIProvider::RmToken_CommodityTransactionResponse> Commodity Transaction Response Error - playerId[1] result[InvalidQuantityError] type[Selling] [Team]";
        assert_eq!(trade(at, no).unwrap().kind, Kind::Refused);
        assert!(trade(at, &no.replace("Selling", "Buying")).is_none());
        let salvage = event(0, Kind::Cargo, 1, "Recycled Material Composite");
        assert_eq!(group(&salvage), "Salvage sold");
        assert_eq!(group(&event(0, Kind::Cargo, 1, "Construction Salvage")), "Salvage sold");
        assert_eq!(group(&event(0, Kind::Cargo, 1, "Party Favors")), "Cargo sold");
        assert_eq!(group(&event(0, Kind::Cargo, 1, "Pressurized Ice")), "Ore and minerals sold");
    }
    #[test]
    fn salvage_claims_find_their_price() {
        let ledger = Ledger::open(true);
        let mut session = sample(now() - 3_600_000);
        let (t, end) = (session.start, session.last);
        let step = |at, delta| Step { at, delta, ship: None };
        session.steps = vec![step(t + 60_400, -10_000), step(t + 600_400, -10_000), step(t + 900_000, -500)];
        session.events = vec![];
        ledger.inner.lock().unwrap().sessions = vec![session.clone(), Session { start: end + BREAK, last: end + 2 * BREAK, steps: vec![], ..session }];
        *ledger.jobs.lock().unwrap() = Default::default();
        // The player had called the second one something else.
        let tag = |at, used| Tag { at, used, class: String::new(), what: vec![], job: None };
        ledger.tag(tag(t + 600_400, Some(jobs::Use::Other)), None).unwrap();
        let took = |at| event(at, Kind::Accepted, 0, "Serious Salvage Offer: Origin 890 Jump");
        ledger.merge(&[took(t + 60_000), took(t + 600_000), took(t + 890_000)]);
        let book = ledger.jobs.lock().unwrap();
        let list: Vec<_> = book.spent.iter().map(|s| (s.at - t, s.amount, s.what.as_str())).collect();
        assert_eq!(list, [(60_400, 10_000, jobs::RIGHTS), (600_400, 10_000, jobs::RIGHTS)]);
        assert!(book.rights().is_empty());
        // Nothing an older build could not read goes into the session.
        assert!(ledger.inner.lock().unwrap().sessions.iter().all(|s| s.events.is_empty()));
    }
    #[test]
    #[ignore = "Reads a copy of this PC's own earnings and jobs, and its game logs"]
    fn local_salvage() {
        let path = std::env::var("DOGLEG_BOOK").expect("a copy of earnings-live.dpapi, with jobs-live.dpapi beside it");
        let dir = std::env::var("DOGLEG_GAME").unwrap_or("../StarCitizen/LIVE".into());
        let ledger = Ledger::at(path);
        ledger.record(&crate::contracts::catch_up(&(dir + "/logbackups"), ledger.since()).0);
        ledger.merge(&[]);
        for j in ledger.jobs.lock().unwrap().view(now()).as_array().unwrap() {
            println!("{j}\n");
        }
        println!("STOCK {}", ledger.stock(now()));
    }
    #[test]
    fn last_price_for_one_item() {
        let sale = |at, count, amount| Event {
            count,
            place: "Levski".into(),
            ..event(at, Kind::Item, amount, "BR-2 Shotgun")
        };
        let mut session = sample(1_800_000_000_000);
        session.events.extend([sale(1, 1, 400), sale(2, 1, 431), sale(3, 5, 2000)]);
        let ledger = Ledger::open(true);
        ledger.inner.lock().unwrap().sessions = vec![session];
        assert_eq!(
            ledger.gear(),
            [json!({"name":"BR-2 Shotgun","price":431,"place":"Levski","at":2})]
        );
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn matching() {
        let steps = |list: &[(i64, i64)]| -> Vec<Step> {
            list.iter().map(|(at, delta)| Step { at: *at, delta: *delta, ship: None }).collect()
        };
        let events = [
            event(100_000, Kind::Cargo, 500, "Gold"),
            event(101_000, Kind::Contract, 0, "Haul"),
            event(103_000, Kind::Cargo, 700, "Iron"),
            event(104_000, Kind::Item, 50, "Helmet"),
            event(300_000, Kind::Purchase, 40, "Water"),
            event(400_000, Kind::RawOre, 0, "Raw ore"),
        ];
        let rows = explain(
            &steps(&[
                (102_000, 500),
                (102_500, 9_000),
                (106_000, 750),
                (301_000, -40),
                (400_500, -900),
                (401_000, 937),
                (500_000, 77),
                (500_001, -5),
            ]),
            &events,
        );
        let got: Vec<_> = rows.iter().map(|r| (r.group, r.label.as_str(), r.delta, r.basis)).collect();
        assert_eq!(
            got,
            [
                ("Ore and minerals sold", "Gold", 500, Some("amount")),
                ("Contracts", "Haul", 9_000, Some("time")),
                // Two sales that reached the balance together.
                ("Ore and minerals sold", "Iron", 700, Some("amount")),
                ("Items sold", "Helmet", 50, Some("amount")),
                ("Purchases", "Water", -40, Some("amount")),
                // A cost beside a raw ore sale is not explained by it.
                ("Other spending", "", -900, None),
                ("Ore and minerals sold", "Raw ore", 937, Some("time")),
                ("Other income", "", 77, None),
                ("Other spending", "", -5, None),
            ]
        );
        // A sale explains one change only, and never one of another size.
        let twice = explain(&steps(&[(102_000, 500), (103_000, 500), (110_000, 499_999)]), &events[..1]);
        assert_eq!(twice[0].basis, Some("amount"));
        assert!(twice[1].basis.is_none() && twice[2].basis.is_none());
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn sessions() {
        let path = std::env::temp_dir().join(format!("dogleg-earnings-{}", rand::random::<u64>()));
        let path = path.to_str().unwrap().to_owned();
        let book = Ledger::at(path.clone());
        let t = 1_800_000_000_000;
        // Unknown balances and menus start nothing.
        book.observe(None, true, t);
        book.observe(Some(5), false, t);
        assert!(book.view(None)["session"].is_null());
        for n in 0..=600 {
            book.observe(Some(if n < 300 { 1000 } else { 4000 }), true, t + n * 1000);
        }
        let sale = event(t + 299_000, Kind::Cargo, 3000, "Gold");
        let old = event(t - 200_000, Kind::Cargo, 3000, "Gold");
        book.merge(&[old.clone(), sale.clone()]);
        book.merge(&[old, sale]);
        let v = book.view(None)["session"].clone();
        assert_eq!((v["earned"].as_i64(), v["spent"].as_i64()), (Some(3000), Some(0)));
        assert_eq!(v["played"], 600_000);
        assert_eq!(v["perHour"], 18_000.);
        assert_eq!(v["rows"].as_array().unwrap().len(), 1);
        assert_eq!(v["groups"][0]["name"], "Ore and minerals sold");
        // The wait before a kick for inactivity is no work, but it was played.
        book.kicked(&[t + 120_000, t + 86_400_000], false);
        book.kicked(&[t + 120_000], false);
        let v = book.view(None)["session"].clone();
        assert_eq!((v["played"].as_i64(), v["idle"].as_i64()), (Some(600_000), Some(120_000)));
        assert_eq!(v["perHour"], 22_500.);
        // Sessions from before kicks were noted wait for the old logs.
        assert_eq!(book.unread(), None);
        book.inner.lock().unwrap().sessions[0].idle = None;
        assert_eq!(book.unread(), Some(t));
        book.kicked(&[], false);
        assert_eq!(book.unread(), Some(t));
        book.kicked(&[], true);
        assert_eq!((book.unread(), &book.view(None)["session"]["perHour"]), (None, &json!(18_000.)));
        // A short outage adds no time played. Its balance change still counts.
        book.observe(Some(3500), true, t + 900_000);
        let v = book.view(None)["session"].clone();
        assert_eq!((v["played"].as_i64(), v["spent"].as_i64()), (Some(600_000), Some(500)));
        book.edit(Edit::Add {
            session: None,
            loads: vec![Typed { work: "Mining".into(), name: " Gold  ore ".into(), scu: 2.5, value: 3100. }],
        })
        .unwrap();
        for (work, name, scu) in [("Piracy", "Gold", 1.), ("Mining", " ", 1.), ("Mining", "Gold", 0.), ("Mining", "Gold", f64::NAN)] {
            let loads = vec![Typed { work: work.into(), name: name.into(), scu, value: 0. }];
            assert!(book.edit(Edit::Add { session: None, loads }).is_err());
        }
        // The jobs of the same log lines are saved beside it.
        assert_eq!(book.jobs.lock().unwrap().view(t)[0]["earned"], 6000);
        // Encrypted on disk, and the same session goes on after a restart.
        assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("Gold"));
        let book = Ledger::at(path.clone());
        assert_eq!(book.view(None)["session"]["loads"][0]["name"], "Gold ore");
        book.observe(Some(3500), true, t + 901_000);
        assert_eq!(book.view(None)["sessions"].as_array().unwrap().len(), 1);
        assert_eq!(book.jobs.lock().unwrap().view(t)[0]["earned"], 6000);
        // A long break starts over from the balance at that moment.
        book.observe(Some(9000), true, t + 901_000 + BREAK + 1);
        let v = book.view(None);
        assert_eq!(v["sessions"].as_array().unwrap().len(), 2);
        assert_eq!(v["session"]["earned"], 0);
        assert!(v["session"]["perHour"].is_null());
        assert_eq!(book.view(Some(t))["session"]["earned"], 3000);
        book.edit(Edit::Delete { session: t }).unwrap();
        assert!(book.view(Some(t))["session"].is_null());
        // A file that cannot be read is set aside, not written over.
        fs::write(&path, b"damaged").unwrap();
        assert!(Ledger::at(path.clone()).view(None)["session"].is_null());
        assert!(!std::path::Path::new(&path).exists());
        let _ = fs::remove_file(beside(&path));
        let name = std::path::Path::new(&path).file_name().unwrap().to_str().unwrap().to_owned();
        for f in fs::read_dir(std::env::temp_dir()).unwrap().flatten() {
            if f.file_name().to_string_lossy().starts_with(&name) {
                let _ = fs::remove_file(f.path());
            }
        }
    }
    #[test]
    fn maintenance() {
        let path = std::env::temp_dir().join(format!("dogleg-service-{}-earnings", rand::random::<u64>()));
        let path = path.to_str().unwrap().to_owned();
        let book = Ledger::at(path.clone());
        let t = now() - 3_600_000;
        let ship = |h2: f64, health: f64| json!({"ship":"Prospector","vehicleClass":"MISC_Prospector","role":1,"vehicleType":1,"landed":true,"h2":h2,"health":health});
        let pay = |balance, s: i64| book.observe(Some(balance), true, t + s * 1000);
        book.ship(&ship(0.5, 1.), 1, t);
        pay(1000, 0);
        pay(900, 60);
        book.ship(&ship(1., 1.), 1, t + 120_000);
        // The log gets a moment to explain it first.
        book.settle(t + 130_000, 600_000);
        assert_eq!(book.open_costs(now()).len(), 1);
        book.settle(t + 200_000, 600_000);
        let v = book.view(None)["session"].clone();
        assert_eq!((v["rows"][0]["group"].as_str(), v["rows"][0]["basis"].as_str()), (Some("Ship maintenance"), Some("ship")));
        assert_eq!((v["rows"][0]["label"].as_str(), v["rows"][0]["place"].as_str()), (Some("Hydrogen refuel"), Some("Prospector")));
        assert!(book.open_costs(now()).is_empty());
        // Two costs in the same time stay open. The player says what they were.
        pay(850, 600);
        pay(830, 610);
        book.ship(&ship(1., 0.9), 1, t + 590_000);
        book.ship(&ship(1., 1.), 1, t + 620_000);
        book.settle(t + 700_000, 600_000);
        let open = book.open_costs(now());
        assert_eq!(open.len(), 2);
        // The ship is known: these were paid in its pilot's seat.
        assert!(open.iter().all(|c| c["class"] == "MISC_Prospector" && c["ship"] == "Prospector"));
        let tag = |s: i64, used| Tag { at: t + s * 1000, used, class: String::new(), what: Vec::new(), job: None };
        let known = Some(("Prospector".to_owned(), "MISC_Prospector".to_owned()));
        assert!(book.tag(tag(600, Some(jobs::Use::Service)), None).is_err());
        assert!(book.tag(tag(601, Some(jobs::Use::Other)), None).is_err());
        book.tag(tag(600, Some(jobs::Use::Service)), known).unwrap();
        book.tag(tag(610, Some(jobs::Use::Refinery)), None).unwrap();
        assert!(book.tag(Tag { job: Some(9), ..tag(610, Some(jobs::Use::Refinery)) }, None).is_err());
        assert!(book.open_costs(now()).is_empty());
        let v = book.view(None)["session"].clone();
        assert_eq!((v["spent"].as_i64(), v["groups"][1]["sum"].as_i64()), (Some(170), Some(-150)));
        // A wrong match can be taken back.
        book.tag(tag(60, None), None).unwrap();
        assert_eq!(book.open_costs(now())[0]["amount"], 100);
        // One payment for all three, as the player says it.
        let known = Some(("Prospector".to_owned(), "MISC_Prospector".to_owned()));
        let all = |what: &[&str]| Tag { what: what.iter().map(|w| w.to_string()).collect(), ..tag(60, Some(jobs::Use::Service)) };
        assert!(book.tag(all(&["Paint"]), known.clone()).is_err());
        assert!(book.tag(all(&["Insurance", "Repair"]), known.clone()).is_err());
        book.tag(all(&["Quantum refuel", "Hydrogen refuel"]), known.clone()).unwrap();
        assert_eq!(book.jobs.lock().unwrap().spent[0].what, "Hydrogen refuel, Quantum refuel");
        // Pages and records from before the fuels were told apart still work.
        book.tag(all(&["Rearm", "Refuel", "Repair"]), known).unwrap();
        let what = |at: i64| book.jobs.lock().unwrap().spent.iter().find(|s| s.at == at).unwrap().what.clone();
        assert_eq!(what(t + 60_000), "Refuel, Repair, Rearm");
        // And as worked out, with the tank seen minutes after the hull was matched.
        book.ship(&ship(0.5, 0.9), 1, t + 1_000_000);
        pay(700, 1010);
        book.ship(&ship(0., 1.), 1, t + 1_015_000);
        book.settle(t + 1_080_000, 600_000);
        assert_eq!(what(t + 1_010_000), "Repair");
        book.ship(&ship(1., 1.), 1, t + 1_400_000);
        book.settle(t + 1_470_000, 600_000);
        assert_eq!(what(t + 1_010_000), "Repair, Hydrogen refuel");
        assert!(book.open_costs(now()).is_empty());
        let _ = fs::remove_file(beside(&path));
        let _ = fs::remove_file(&path);
    }
    #[test]
    fn when_a_cost_pops_up() {
        // Nothing shows before the log had its say.
        assert_eq!(pops(1_000), None);
        // The count and the question come together, and for hours only the count.
        assert_eq!((pops(POPUP), pops(POPUP_UNTIL)), (Some(true), Some(false)));
    }
    #[test]
    fn insurance() {
        let row = "<2026-12-24T16:06:32.310Z> [Notice] <Claim request sent> Sending claim request [46f73f16-0000-4000-8000-000000000001] to server for entitlement [urn:sc:global:entitlement:uuid:11111111-0000-4000-8000-000000000002]. Expedited: 0 [Team_GameServices][ASOP][Entitlement][Insurance]";
        let e = claim("2026-12-24T16:06:32.310Z", row).unwrap();
        assert_eq!((e.kind, e.label.as_str()), (Kind::Claim, "11111111-0000-4000-8000-000000000002"));
        assert!(claim("2026-12-24T16:06:32.310Z", "[Notice] <RmTokenResponseClaim> Received").is_none());
        let path = std::env::temp_dir().join(format!("dogleg-claim-{}-earnings", rand::random::<u64>()));
        let path = path.to_str().unwrap().to_owned();
        let book = Ledger::at(path.clone());
        let t = now() - 3_600_000;
        let sit = |class: &str, s: i64, health: f64| {
            let d = json!({"ship":class,"vehicleClass":class,"role":1,"vehicleType":1,"landed":true,"health":health});
            book.ship(&d, 1, t + s * 1000);
        };
        let pay = |balance, s: i64| book.observe(Some(balance), true, t + s * 1000);
        let event = |s: i64, id: &str| event(t + s * 1000, Kind::Claim, 0, id);
        let find = |s: i64| book.jobs.lock().unwrap().spent.iter().find(|x| x.at == t + s * 1000).cloned();
        sit("OLD", 0, 0.5);
        pay(10_000, 1);
        pay(7_000, 61);
        // A repair seen on another ship at that time does not take it.
        sit("OLD", 62, 1.);
        book.merge(&[event(60, "one")]);
        assert!(find(61).is_none());
        let open = book.open_costs(now());
        assert_eq!((open[0]["claim"].as_bool(), open[0]["class"].as_str()), (Some(true), Some("")));
        // The ship boarded next is the claimed one, also when the log comes again.
        sit("NEW", 120, 1.);
        book.merge(&[event(60, "one")]);
        let s = find(61).unwrap();
        assert_eq!((s.what.as_str(), s.class.as_str(), s.amount, s.guess), ("Insurance", "NEW", 3000, true));
        assert_eq!(book.view(None)["session"]["groups"][0]["name"], "Insurance");
        // Taken back, it stays open until the player answers.
        let tag = |used, what: &[&str]| Tag { at: t + 61_000, used, class: String::new(), what: what.iter().map(|w| w.to_string()).collect(), job: None };
        book.tag(tag(None, &[]), None).unwrap();
        book.merge(&[event(60, "one")]);
        assert_eq!(book.open_costs(now())[0]["class"], "NEW");
        // Even weeks later.
        assert_eq!(book.open_costs(now() + 30 * 86_400_000).len(), 1);
        book.tag(tag(Some(jobs::Use::Service), &["Insurance"]), Some(("Other".into(), "OTHER".into()))).unwrap();
        assert!(book.open_costs(now()).is_empty());
        // The next claim of that ship needs no boarding.
        pay(6_000, 601);
        book.merge(&[event(60, "one"), event(600, "one")]);
        assert_eq!(find(601).unwrap().class, "OTHER");
        // A free one leaves nothing, and saved records read the same again.
        book.merge(&[event(900, "one")]);
        book.save().unwrap();
        let again = Ledger::at(path.clone());
        assert_eq!(again.jobs.lock().unwrap().spent, book.jobs.lock().unwrap().spent);
        assert!(again.open_costs(now()).is_empty() && again.jobs.lock().unwrap().claimed().is_empty());
        let _ = fs::remove_file(beside(&path));
        let _ = fs::remove_file(&path);
    }
    #[test]
    fn ships_and_payouts() {
        let path = std::env::temp_dir().join(format!("dogleg-profit-{}-earnings", rand::random::<u64>()));
        let path = path.to_str().unwrap().to_owned();
        let book = Ledger::at(path.clone());
        let t = now() - 3_600_000;
        // Paid before any ship was noted, then after flying one.
        book.observe(Some(1000), true, t);
        book.observe(Some(1500), true, t + 1000);
        let fly = |class: &str, n: u64, landed: bool| {
            let d = json!({"ship":class,"vehicleClass":class,"vehicleType":1,"role":1,"landed":landed,"jumpState":2,"speed":100.});
            book.ship(&d, n, t + 2000 + n as i64 * 100);
        };
        for n in 1..=11 {
            fly("SHIP_A", n, n == 1);
        }
        fly("SHIP_B", 12, true);
        book.observe(Some(3500), true, t + 5000);
        book.explainable(&[event(t, Kind::Contract, 0, "First"), event(t + 5000, Kind::Contract, 0, "Second")]);
        let trips = json!([{"start":t - 60_000,"duration":30_000,"class":"SHIP_C","ship":"C","stats":null},
            {"start":t - 90_000,"duration":10_000,"class":"SHIP_D","ship":"D"}]);
        book.recall(&trips);
        // The log gets its moment. After that each payout is kept once.
        book.credit(t + 6000, false);
        assert!(book.jobs.lock().unwrap().takes.is_empty());
        book.credit(now(), false);
        book.credit(now(), true);
        let got: Vec<_> = book.jobs.lock().unwrap().takes.iter()
            .map(|t| (t.label.clone(), t.amount, t.ship.clone().unwrap().class)).collect();
        assert_eq!(got, [("First".into(), 500, "SHIP_C".into()), ("Second".into(), 2000, "SHIP_B".to_owned())]);
        let v = book.view(None)["session"].clone();
        let f = &v["flights"][0];
        assert_eq!((f["class"].as_str(), f["totals"]["takeoffs"].as_i64(), f["totals"]["airborne"].as_i64()), (Some("SHIP_A"), Some(1), Some(900)));
        assert_eq!((v["done"][1]["title"].as_str(), v["done"][1]["paid"].as_i64()), (Some("Second"), Some(2000)));
        // Deleting the session takes its payouts along.
        book.edit(Edit::Delete { session: t }).unwrap();
        assert!(book.jobs.lock().unwrap().takes.is_empty());
        let _ = fs::remove_file(beside(&path));
        let _ = fs::remove_file(&path);
    }
    #[test]
    #[ignore = "Reads this PC's own game logs"]
    fn local_trades() {
        let dir = std::env::var("DOGLEG_GAME").unwrap_or("../StarCitizen/LIVE".into());
        let mut groups: BTreeMap<&str, (usize, i64)> = BTreeMap::new();
        let mut unnamed = 0;
        for f in fs::read_dir(dir + "/logbackups").unwrap().flatten() {
            let text = fs::read(f.path()).unwrap();
            for row in String::from_utf8_lossy(&text).lines() {
                let at = row.strip_prefix('<').and_then(|r| r.split_once('>'));
                if let Some(e) = at.and_then(|(at, _)| trade(at, row)) {
                    let g = groups.entry(group(&e)).or_default();
                    g.0 += 1;
                    g.1 += e.amount;
                    unnamed += usize::from(e.label == "Unnamed commodity");
                }
            }
        }
        println!("{groups:?}, {unnamed} unnamed");
    }
    #[test]
    fn sample_adds_up() {
        let v = sample(now()).report(&[]);
        assert_eq!(v["earned"], 316_061);
        assert_eq!(v["spent"], 36_516);
        assert_eq!(v["perHour"], 158_031.);
        assert_eq!(v["explained"], 306_061);
        assert_eq!(v["net"], 279_545);
        // The gun it bought is left out of the pace, the other cost is not.
        let pace = Ledger::open(true).pace(now());
        assert_eq!(pace.balance, Some(1_279_545));
        assert_eq!(pace.hourly, Some((279_545. + 28_116.) / 2.));
    }
}
