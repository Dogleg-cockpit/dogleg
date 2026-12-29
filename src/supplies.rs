//! Food, drink, pens and magazines: what was bought, and what was probably
//! used. The game logs a purchase with its price. It never logs a bite, a shot
//! or a reload, so use is worked out from what the player takes in hand or
//! fits, less what goes back soon after. Always shown as an estimate.
use crate::{earnings, inventory::field, names};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

/// Something put back this soon after it was taken was not used up.
const BACK: i64 = 10 * 60_000;
/// No estimate of what to buy before this much play and use.
const HOURS: f64 = 20.;
const USED: i64 = 10;
const HOUR: f64 = 3_600_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Food,
    Medical,
    Ammo,
}
/// Each major patch takes these away.
pub fn wiped(class: &str) -> bool {
    kind(class).is_some()
}
fn kind(class: &str) -> Option<Kind> {
    let c = class.to_ascii_lowercase();
    if c.starts_with("drink_") || c.starts_with("food_") {
        Some(Kind::Food)
    } else if c.starts_with("crlf_consumable_") || c.starts_with("crlf_medgun_vial") {
        Some(Kind::Medical)
    } else if c.ends_with("_mag") {
        Some(Kind::Ammo)
    } else {
        None
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    at: i64,
    class: String,
    n: i64,
    /// What a purchase cost in all. None for something taken out to use.
    cost: Option<i64>,
}
/// One run of the game, from the first line of its log to the last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    end: i64,
    /// Such as "4.10". Ammo and supplies go when this changes.
    version: String,
    /// The exact build, such as "5.0.205.51942". A hotfix changes only this.
    #[serde(default)]
    build: String,
}
/// The build played last, and what came before it.
pub struct Patched<'a> {
    pub version: &'a str,
    pub build: &'a str,
    /// When its first session began.
    pub at: i64,
    /// Whether the version changed too, and not only the build.
    pub major: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Supplies {
    events: BTreeMap<String, Event>,
    /// By start time.
    sessions: BTreeMap<i64, Session>,
}

/// Reads one session's log, line by line.
#[derive(Default)]
pub struct Reader {
    begun: Option<i64>,
    build: String,
    pub found: Supplies,
    buying: Option<Event>,
    /// Taken out, not yet answered by the game, by request number.
    asked: HashMap<String, Event>,
    /// Put into a bag or an inventory, not yet answered.
    storing: HashMap<String, Event>,
    /// Bought at a counter and still in hand, so storing one is not a return.
    held: HashMap<String, i64>,
}
impl Reader {
    /// Any line with a time, so the length of the session is known.
    pub fn tick(&mut self, stamp: &str, rest: &str) {
        let Some(at) = earnings::stamp(stamp) else {
            return;
        };
        let begun = *self.begun.get_or_insert(at);
        if let Some(s) = self.found.sessions.get_mut(&begun) {
            s.end = s.end.max(at);
        } else if let Some(v) = rest.trim().strip_prefix("FileVersion: ") {
            if !v.is_empty() && v.len() < 40 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                self.build = v.into();
            }
        } else if let Some(v) = rest.trim().strip_prefix("Branch: sc-alpha-") {
            let version = v.split('.').take(2).collect::<Vec<_>>().join(".");
            if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                self.found.sessions.insert(begun, Session { end: at, version, build: self.build.clone() });
            }
        }
    }
    pub fn observe(&mut self, at: i64, tag: &str, rest: &str) {
        let supply = |key| {
            let class = names::class(field(rest, key)?);
            kind(class).map(|_| class.to_owned())
        };
        match tag {
            "EquipItem" | "StoreItem" => {
                if let (Some(n), Some(class)) = (field(rest, "Request["), supply(" Class[")) {
                    let e = Event { at, class, n: 1, cost: None };
                    let list = if tag == "EquipItem" { &mut self.asked } else { &mut self.storing };
                    list.insert(n.into(), e);
                }
            }
            "Player Inventory Request Complete" => {
                let Some(n) = field(rest, "Request[") else {
                    return;
                };
                let (taken, stored) = (self.asked.remove(n), self.storing.remove(n));
                if field(rest, " Result[") != Some("Succeed") {
                    return;
                }
                if let Some(e) = taken {
                    self.found.events.insert(format!("{}-{n}", e.at), e);
                }
                if let Some(e) = stored {
                    self.back(&e);
                }
            }
            _ if tag.ends_with("::SendShopBuyRequest")
                || tag.ends_with("::SendStandardItemBuyRequest") =>
            {
                self.buying = (|| {
                    let number = |key| field(rest, key)?.parse::<f64>().ok();
                    Some(Event {
                        at,
                        class: supply(" itemName[")?,
                        n: number(" quantity[").filter(|n| (1. ..=1e6).contains(n))? as i64,
                        cost: Some(number(" client_price[").filter(|n| (0. ..=1e12).contains(n))? as i64),
                    })
                })();
            }
            _ if tag.ends_with("::RmShopFlowResponse") => {
                if let Some(e) = self.buying.take()
                    && rest.contains(" result[Success]")
                    && !rest.contains(" type[Selling]")
                {
                    // A food cart hands it over. A shop terminal delivers it.
                    if tag.contains("ShoppingProvider") {
                        *self.held.entry(e.class.clone()).or_default() += e.n;
                    }
                    self.found.events.insert(format!("{}-shop", e.at), e);
                }
            }
            _ => {}
        }
    }
    fn back(&mut self, stored: &Event) {
        if let Some(n) = self.held.get_mut(&stored.class).filter(|n| **n > 0) {
            *n -= 1;
            return;
        }
        let last = self.found.events.iter().filter(|(_, e)| {
            e.cost.is_none()
                && e.class == stored.class
                && (0..=BACK).contains(&(stored.at - e.at))
        });
        if let Some(key) = last.max_by_key(|(_, e)| e.at).map(|(k, _)| k.clone()) {
            self.found.events.remove(&key);
        }
    }
}
#[derive(Default)]
struct Sum {
    bought: i64,
    cost: i64,
    used: i64,
}
impl Sum {
    fn add(&mut self, e: &Event) {
        match e.cost {
            Some(cost) => {
                self.bought += e.n;
                self.cost += cost;
            }
            None => self.used += e.n,
        }
    }
}
impl Supplies {
    /// Whether `new` tells anything this does not hold. The end of the running
    /// session moves with every line, so only a jump of minutes counts.
    pub fn lacks(&self, new: &Self) -> bool {
        new.sessions.iter().any(|(at, s)| {
            self.sessions.get(at).is_none_or(|old| s.end - old.end > 5 * 60_000 || s.build != old.build)
                || new.events.range(at.to_string()..).any(|(k, _)| !self.events.contains_key(k))
                || self.of(*at, s.end).any(|k| !new.events.contains_key(k))
        })
    }
    fn of(&self, from: i64, to: i64) -> impl Iterator<Item = &String> {
        self.events
            .iter()
            .filter(move |(_, e)| (from..=to).contains(&e.at))
            .map(|(k, _)| k)
    }
    /// A log read again replaces what it told before.
    pub fn take(&mut self, new: &Self) {
        for (at, s) in &new.sessions {
            let old: Vec<_> = self.of(*at, s.end).cloned().collect();
            old.iter().for_each(|k| {
                self.events.remove(k);
            });
            self.sessions.insert(*at, s.clone());
        }
        self.events.extend(new.events.clone());
    }
    /// None while only one build is known.
    pub fn patched(&self) -> Option<Patched<'_>> {
        let now = self.sessions.values().next_back()?;
        let mut first = None;
        for (at, s) in self.sessions.iter().rev() {
            if (&s.version, &s.build) != (&now.version, &now.build) {
                return first.map(|at| Patched {
                    version: &now.version,
                    build: &now.build,
                    at,
                    major: s.version != now.version,
                });
            }
            first = Some(*at);
        }
        None
    }
    /// When the version now played was first started. Hotfixes since then do
    /// not move it. None while only one version is known.
    pub fn upgraded(&self) -> Option<i64> {
        let version = &self.sessions.values().next_back()?.version;
        let mut last = self.sessions.iter().rev();
        let old = last.find(|(_, s)| s.version != *version)?.0;
        self.sessions.range(old + 1..).next().map(|(at, _)| *at)
    }
    /// The build this has and the other does not know.
    pub fn new_build(&self, known: &Self) -> Option<&str> {
        let now = &self.sessions.values().next_back()?.build;
        (!now.is_empty() && !known.sessions.values().any(|s| s.build == *now)).then_some(now)
    }
    fn version(&self, at: i64) -> &str {
        self.sessions.range(..=at).next_back().map_or("", |(_, s)| &s.version)
    }
    pub fn view(&self, name: impl Fn(&str) -> String) -> Value {
        // Versions in the order they were played.
        let mut patches: Vec<(&str, i64, i64, f64)> = vec![];
        for (at, s) in &self.sessions {
            let hours = (s.end - at) as f64 / HOUR;
            match patches.last_mut() {
                Some(p) if p.0 == s.version => {
                    p.2 = s.end;
                    p.3 += hours;
                }
                _ => patches.push((&s.version, *at, s.end, hours)),
            }
        }
        let hours: f64 = patches.iter().map(|p| p.3).sum();
        let mut items: BTreeMap<&str, (Sum, BTreeMap<&str, Sum>)> = BTreeMap::new();
        for e in self.events.values() {
            let (all, by) = items.entry(&e.class).or_default();
            all.add(e);
            by.entry(self.version(e.at)).or_default().add(e);
        }
        let show = |s: &Sum| json!({"bought":s.bought,"cost":s.cost,"used":s.used});
        let mut rows: Vec<_> = items
            .iter()
            .map(|(class, (all, by))| {
                let enough = hours >= HOURS && all.used >= USED;
                let rate = enough.then(|| (all.used as f64 * 10. / hours * 10.).round() / 10.);
                let by: BTreeMap<_, _> = by.iter().map(|(v, s)| (*v, show(s))).collect();
                (
                    std::cmp::Reverse(all.used + all.bought),
                    json!({"item":class,"name":name(class),"kind":kind(class),"all":show(all),"by":by,"rate":rate}),
                )
            })
            .collect();
        rows.sort_by_key(|(n, _)| *n);
        json!({
            "patches":patches.iter().rev().map(|p| json!({"version":p.0,"from":p.1,"to":p.2,"hours":p.3.round()})).collect::<Vec<_>>(),
            "items":rows.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        })
    }
}

/// Follows the hunger and hydration levels and tells of each rise once it is
/// over. Tried out in a trace first: how far one drink lifts them is not known.
#[derive(Default)]
pub struct Levels {
    /// Level at the start of a rise, the highest since, and when that was.
    rise: [Option<(f64, f64, i64)>; 2],
    last: [Option<f64>; 2],
}
impl Levels {
    pub fn observe(&mut self, data: &Value, at: i64) -> Vec<String> {
        let mut told = vec![];
        for (i, key) in ["nutrition", "hydration"].into_iter().enumerate() {
            let Some(now) = data[key].as_f64() else {
                (self.last[i], self.rise[i]) = (None, None);
                continue;
            };
            if let Some(before) = self.last[i].replace(now)
                && now > before + 0.0005
            {
                let start = self.rise[i].map_or(before, |r| r.0);
                self.rise[i] = Some((start, now, at));
            }
            if let Some((from, to, _)) = self.rise[i].filter(|r| at - r.2 > 5000) {
                self.rise[i] = None;
                if to - from >= 0.01 {
                    told.push(format!("{key} {:.0}% to {:.0}%", from * 100., to * 100.));
                }
            }
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(rows: &[(&str, &str, &str)]) -> Reader {
        let mut r = Reader::default();
        for (time, tag, rest) in rows {
            let stamp = format!("2026-12-20T{time}.000Z");
            r.tick(&stamp, rest);
            r.observe(earnings::stamp(&stamp).unwrap(), tag, rest);
        }
        r
    }
    const DONE: &str = "Player Inventory Request Complete";
    #[test]
    fn bought_and_used() {
        let r = read(&[
            ("10:00:00", "", "Branch: sc-alpha-5.0.0"),
            ("10:01:00", "CEntityComponentShoppingProvider::SendStandardItemBuyRequest",
                "Sending - shopName[Cart] client_price[7.000000] itemName[Drink_bottle_a] quantity[1] currencyType[UEC]"),
            ("10:01:01", "CEntityComponentShoppingProvider::RmShopFlowResponse", "Response - playerId[1] result[Success]"),
            // Bought at the cart and put away: not a return.
            ("10:02:00", "StoreItem", "Request[1] store 'x' Class[Drink_bottle_a] Rank[a]"),
            ("10:02:01", DONE, "Request[1] Type[Store] Result[Succeed]"),
            ("10:03:00", "EquipItem", "Request[2] equip Class[Drink_bottle_a] Rank[a]"),
            ("10:03:01", DONE, "Request[2] Type[Interaction] Result[Succeed]"),
            // Taken out and put back.
            ("10:20:00", "EquipItem", "Request[3] equip Class[Drink_bottle_a] Rank[a]"),
            ("10:20:01", DONE, "Request[3] Type[Interaction] Result[Succeed]"),
            ("10:21:00", "StoreItem", "Request[4] store 'x' Class[Drink_bottle_a] Rank[a]"),
            ("10:21:01", DONE, "Request[4] Type[Store] Result[Succeed]"),
            // Refused by the game, and not a supply.
            ("10:30:00", "EquipItem", "Request[5] equip Class[Drink_bottle_a] Rank[a]"),
            ("10:30:01", DONE, "Request[5] Type[Interaction] Result[Failed]"),
            ("10:31:00", "EquipItem", "Request[6] equip Class[Demo_Helmet] Rank[a]"),
            ("11:00:00", DONE, "Request[6] Type[Interaction] Result[Succeed]"),
        ]);
        let mut all = Supplies::default();
        assert!(all.lacks(&r.found));
        all.take(&r.found);
        assert!(!all.lacks(&r.found));
        all.take(&r.found);
        let v = all.view(str::to_owned);
        assert_eq!(v["items"].as_array().unwrap().len(), 1);
        assert_eq!(v["items"][0]["all"], json!({"bought":1,"cost":7,"used":1}));
        assert_eq!(v["items"][0]["by"]["5.0"]["used"], 1);
        assert_eq!((&v["patches"][0]["version"], &v["patches"][0]["hours"]), (&json!("5.0"), &json!(1.0)));
        // One drink in an hour says nothing about what to buy.
        assert!(v["items"][0]["rate"].is_null());
    }
    #[test]
    fn rate_needs_enough_play() {
        let mut s = Supplies::default();
        s.sessions.insert(0, Session { end: (40. * HOUR) as i64, version: "5.0".into(), build: String::new() });
        for i in 0..20 {
            s.events.insert(i.to_string(), Event { at: i, class: "Food_bar".into(), n: 1, cost: None });
        }
        assert_eq!(s.view(str::to_owned)["items"][0]["rate"], 5.0);
    }
    #[test]
    fn levels_tell_of_a_rise() {
        let mut l = Levels::default();
        let mut told = vec![];
        for (s, h) in [(0, 0.4), (1, 0.399), (2, 0.5), (3, 0.62), (5, 0.62), (9, 0.619), (20, 0.61)] {
            told.extend(l.observe(&json!({"hydration":h}), s * 1000));
        }
        assert_eq!(told, ["hydration 40% to 62%"]);
    }
}
