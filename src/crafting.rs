//! What the player can craft from what they own. The recipes, what quality does
//! to an item and where materials are found come from the game's files. What is
//! owned comes from the storage scan. The log has no line for crafting, so the
//! player says what was made, and that comes off the scanned amounts until the
//! next scan. Nothing here reaches the game.
use crate::{App, cargo::Material, control::Access, earnings, fixed::Fixed, inventory::{self, Inside}, mining};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, LazyLock},
    time::Duration,
};
#[cfg(test)]
use std::fs;

static TABLE: LazyLock<Value> = LazyLock::new(|| {
    let mut table: Value = serde_json::from_str(crate::tables::CRAFTING).expect("valid crafting table");
    // What a rock shows on a scan, for the mining list.
    table["rocks"] = mining::rocks();
    table
});
/// The most of one thing on the build list, and the most things.
const MANY: u32 = 99;
const MOST: usize = 60;
/// Crafts remembered. Older ones are long before the last scan.
const KEPT: usize = 200;
/// Amounts are counted in millionths, of an SCU or of a piece.
const PART: f64 = 1e6;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Want {
    n: u32,
    /// The lowest quality of material to use for it.
    q: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Use {
    name: String,
    quality: Option<u32>,
    /// SCU, or pieces of a gem.
    amount: f64,
    /// The number of the Stor-All it came out of. The server fills this in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Made {
    at: i64,
    id: String,
    n: u32,
    uses: Vec<Use>,
    /// Where. Empty takes the materials wherever they are.
    #[serde(default)]
    place: String,
}
/// The quality of some of a lot, as the player read it in the game. The
/// scan did not read it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Grade {
    name: String,
    place: String,
    /// The number of the Stor-All it is in.
    from: Option<String>,
    quality: u32,
    /// Of what was there at `since`, the count it was entered for.
    amount: f64,
    since: i64,
}
impl Lot {
    /// Nothing yet of a material at a place.
    fn at(name: &str, place: &str, from: Option<String>) -> Self {
        Lot {
            name: name.into(),
            quality: None,
            amount: 0.,
            loose: false,
            boxes: 0,
            place: place.into(),
            at: 0,
            inside: None,
            doubt: false,
            from,
            hand: false,
            fell: false,
        }
    }
}
impl Grade {
    fn of(&self, lot: &Lot) -> bool {
        self.name == lot.name && self.place == lot.place && self.from == lot.from
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    grades: Vec<Grade>,
    /// By blueprint id.
    wants: BTreeMap<String, Want>,
    made: Vec<Made>,
    /// The station to craft at. Empty is the one with the most materials.
    at: String,
}
pub struct Bench {
    path: Option<String>,
    book: Mutex<Book>,
    /// Materials the build list still lacks, by the name on a rock.
    lacks: Mutex<BTreeSet<String>>,
}
/// An amount of something of one quality. Unknown where the scan has none.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Lot {
    name: String,
    quality: Option<u32>,
    /// SCU, or pieces when `loose`.
    amount: f64,
    loose: bool,
    boxes: u32,
    place: String,
    at: i64,
    /// The Stor-All it is in, by the player's name for it.
    #[serde(rename = "box")]
    inside: Option<String>,
    /// That box may have changed since the player entered what is in it.
    doubt: bool,
    #[serde(rename = "id")]
    from: Option<String>,
    /// The player entered the quality.
    hand: bool,
    /// There is less now than the player entered qualities for.
    fell: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Short {
    name: String,
    need: f64,
    /// Of what is needed, how much is there.
    have: f64,
    /// The lowest quality that will do.
    q: u32,
    loose: bool,
    /// What the other stations have of the rest. The fabricator does not reach it.
    away: f64,
    /// What is left here of each quality, too little for one part.
    bits: Vec<Bit>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Bit {
    quality: Option<u32>,
    left: f64,
}
impl Made {
    fn covers(&self, place: &str) -> bool {
        self.place.is_empty() || self.place == place
    }
}
fn whole(n: f64) -> i64 {
    (n * PART).round() as i64
}
type Need = (&'static str, u32, i64, bool);
/// One craft of it: material, lowest quality, amount, and whether in pieces.
/// Some recipes take one of two materials for a part, or only some of their
/// parts. `has` says what is there, so the list asks for what the player has
/// and not for the first one named.
fn needs(id: &str, has: &dyn Fn(&Need) -> bool) -> Vec<Need> {
    let Some(recipe) = TABLE["items"][id].as_u64().and_then(|n| TABLE["recipes"].get(n as usize)) else {
        return vec![];
    };
    let parts = recipe["parts"].as_array().map_or(&[][..], Vec::as_slice);
    let pick = recipe["pick"].as_u64().map_or(parts.len(), |n| n as usize);
    let option = |one: &'static Value| -> Option<Need> {
        let least = one["min"].as_u64().unwrap_or(0) as u32;
        Some((one["name"].as_str()?, least, whole(one["amount"].as_f64()?), one["unit"].is_null()))
    };
    let mut chosen: Vec<Need> = parts
        .iter()
        .filter_map(|p| {
            let any: Vec<Need> = p["any"].as_array()?.iter().filter_map(option).collect();
            any.iter().find(|n| has(n)).or(any.first()).copied()
        })
        .collect();
    if pick < chosen.len() {
        // Those at hand first, otherwise in the recipe's order.
        chosen.sort_by_key(|n| !has(n));
        chosen.truncate(pick);
    }
    chosen
}
/// What the list needs and lacks. Each part takes one quality, so a lot counts
/// only where it has enough for a whole part.
fn lacking(wants: &BTreeMap<String, Want>, stock: &[Lot], at: &str) -> Vec<Short> {
    let mut left: Vec<(&Lot, i64)> = vec![];
    for lot in stock {
        // One quality adds up, in the storage and in boxes.
        let same = |(l, _): &&mut (&Lot, i64)| (&l.name, l.quality, &l.place) == (&lot.name, lot.quality, &lot.place);
        match left.iter_mut().find(same) {
            Some((_, n)) => *n += whole(lot.amount),
            None => left.push((lot, whole(lot.amount))),
        }
    }
    left.sort_by_key(|(l, _)| l.quality);
    // A quality that is not known will do only where any does.
    let good = |lot: &Lot, name: &str, q| lot.name == name && (q == 0 || lot.quality.is_some_and(|have| have >= q));
    let mut need: BTreeMap<(u32, &str, bool), Vec<i64>> = BTreeMap::new();
    for (id, want) in wants {
        let has = |n: &Need| left.iter().any(|(l, have)| good(l, n.0, n.1.max(want.q)) && *have >= n.2);
        for (name, least, amount, loose) in needs(id, &has) {
            let parts = need.entry((least.max(want.q), name, loose)).or_default();
            parts.extend(std::iter::repeat_n(amount, want.n as usize));
        }
    }
    let mut all: Vec<Short> = vec![];
    // The strictest first, each from the poorest that will do.
    for ((q, name, loose), mut parts) in need.into_iter().rev() {
        parts.sort_by(|a, b| b.cmp(a));
        let mut take = |part: i64, here: bool| {
            let lot = left.iter_mut().find(|(l, n)| good(l, name, q) && (l.place == at) == here && *n >= part);
            lot.map(|(_, n)| *n -= part).is_some()
        };
        let need: i64 = parts.iter().sum();
        parts.retain(|part| !take(*part, true));
        let open: i64 = parts.iter().sum();
        parts.retain(|part| !take(*part, false));
        all.push(Short {
            name: name.into(),
            need: need as f64 / PART,
            have: (need - open) as f64 / PART,
            q,
            loose,
            away: (open - parts.iter().sum::<i64>()) as f64 / PART,
            bits: vec![],
        });
    }
    for short in all.iter_mut().filter(|s| s.have < s.need) {
        let rest = left.iter().filter(|(l, n)| good(l, &short.name, short.q) && l.place == at && *n > 0);
        short.bits = rest.map(|(l, n)| Bit { quality: l.quality, left: *n as f64 / PART }).collect();
        short.bits.sort_by(|a, b| b.left.total_cmp(&a.left));
    }
    all.sort_by(|a, b| (&a.name, a.q).cmp(&(&b.name, b.q)));
    all
}
/// What crafts between two times took of one quality of a lot.
fn used(made: &[Made], lot: &Lot, quality: u32, after: i64, until: i64) -> i64 {
    made.iter()
        .filter(|m| m.at > after && m.at <= until && m.covers(&lot.place))
        .flat_map(|m| &m.uses)
        .filter(|u| u.name == lot.name && u.from == lot.from && u.quality == Some(quality))
        .map(|u| whole(u.amount))
        .sum()
}
/// Puts the qualities the player entered on what was read without one. A
/// quality that was read is never changed. A later count keeps them: what
/// crafts took is off them, and what else is gone comes off what has no
/// quality, then off the lowest one, and is said.
fn graded(stock: Vec<Lot>, grades: &[Grade], made: &[Made]) -> Vec<Lot> {
    let read: Vec<Lot> = stock.iter().filter(|l| l.quality.is_some()).cloned().collect();
    let mut left: Vec<(&Grade, i64)> = grades.iter().map(|g| (g, whole(g.amount))).collect();
    for (g, n) in &mut left {
        let at = stock.iter().filter(|l| l.quality.is_none() && g.of(l)).max_by_key(|l| l.at);
        if let Some(lot) = at.filter(|_| !read.iter().any(|l| g.of(l) && l.quality == Some(g.quality))) {
            *n -= used(made, lot, g.quality, g.since, lot.at);
        }
    }
    left.retain(|(_, n)| *n > 0);
    left.sort_by_key(|(g, _)| std::cmp::Reverse(g.quality));
    let mut all = vec![];
    for lot in stock {
        let mut open = whole(lot.amount);
        let mut boxes = lot.boxes;
        for (g, n) in left.iter_mut().filter(|(g, _)| lot.quality.is_none() && g.of(&lot)) {
            let take = open.min(*n);
            if take > 0 {
                (open, *n) = (open - take, *n - take);
                let boxes = std::mem::take(&mut boxes);
                all.push(Lot { quality: Some(g.quality), amount: take as f64 / PART, boxes, hand: true, ..lot.clone() });
            }
        }
        if open > 0 {
            all.push(Lot { amount: open as f64 / PART, boxes, ..lot });
        }
    }
    for lot in all.iter_mut().filter(|l| l.hand) {
        lot.fell = left.iter().any(|(g, n)| *n > 0 && g.of(lot));
    }
    all
}
/// Take what was used since a lot was scanned out of it. The amount never goes
/// below zero: then the scan or the note was off.
fn spend(stock: &mut Vec<Lot>, made: &[Made]) {
    for (m, used) in made.iter().flat_map(|m| m.uses.iter().map(move |u| (m, u))) {
        let mut open = whole(used.amount);
        for lot in stock.iter_mut() {
            if lot.name == used.name && lot.quality == used.quality && lot.from == used.from && m.at > lot.at && m.covers(&lot.place)
            {
                let take = open.min(whole(lot.amount));
                lot.amount = (whole(lot.amount) - take) as f64 / PART;
                open -= take;
            }
        }
    }
    stock.retain(|l| l.amount > 0.);
}
/// Where a craft took its materials from: the storage first, then the boxes. A
/// later scan of Cargo covers the first, and must not take it off a box instead.
fn split(uses: Vec<Use>, stock: &[Lot], place: &str) -> Vec<Use> {
    let mut all = vec![];
    for used in uses {
        let mut open = whole(used.amount);
        let mut lots: Vec<&Lot> = stock.iter().filter(|l| l.name == used.name && l.quality == used.quality).collect();
        lots.retain(|l| place.is_empty() || l.place == place);
        lots.sort_by_key(|l| l.from.is_some());
        for lot in lots {
            let take = open.min(whole(lot.amount));
            if take > 0 {
                all.push(Use { amount: take as f64 / PART, from: lot.from.clone(), ..used.clone() });
                open -= take;
            }
        }
        if open > 0 {
            all.push(Use { amount: open as f64 / PART, from: None, ..used });
        }
    }
    all
}
/// Gems are items at the terminal, not boxes of cargo, and have their own quality in
/// the scan. Their names are the ones recipes ask for by the piece.
static GEMS: LazyLock<BTreeSet<&str>> = LazyLock::new(|| {
    let recipes = TABLE["recipes"].as_array().map_or(&[][..], Vec::as_slice);
    recipes
        .iter()
        .flat_map(|r| r["parts"].as_array().into_iter().flatten())
        .flat_map(|p| p["any"].as_array().into_iter().flatten())
        .filter(|o| o["unit"].is_null())
        .filter_map(|o| o["name"].as_str())
        .collect()
});
fn lots(materials: Vec<Material>, items: &[Value], boxes: Vec<Inside>, place: impl Fn(&str) -> String) -> Vec<Lot> {
    let mut all: Vec<Lot> = materials
        .into_iter()
        .map(|m| Lot {
            name: m.name,
            // Fuel and construction boxes read 0, which is no quality.
            quality: m.quality.filter(|q| *q > 0),
            amount: m.amount as f64 / 1000.,
            loose: false,
            boxes: m.boxes,
            place: place(&m.place),
            at: m.at,
            inside: None,
            doubt: false,
            from: None,
            hand: false,
            fell: false,
        })
        .collect();
    for i in items {
        let Some(name) = i["name"].as_str().filter(|n| GEMS.contains(n)) else { continue };
        let mut left = i["n"].as_i64().unwrap_or(0);
        // Best first. When some are gone since the scan, the log did not say
        // which, so they come off the ones without a quality, then the lowest.
        let mut parts: Vec<(Option<u32>, i64)> = vec![];
        for g in i["grades"].as_array().into_iter().flatten() {
            let n = left.min(g[1].as_i64().unwrap_or(0));
            if n > 0 {
                parts.push((g[0].as_u64().map(|q| q as u32).filter(|q| *q > 0), n));
                left -= n;
            }
        }
        if left > 0 || parts.is_empty() {
            parts.push((None, left));
        }
        all.extend(parts.into_iter().map(|(quality, n)| Lot {
            name: name.into(),
            quality,
            amount: n as f64,
            loose: true,
            boxes: 0,
            place: i["station"].as_str().or(i["place"].as_str()).unwrap_or_default().into(),
            at: i["at"].as_i64().unwrap_or(0),
            inside: i["station"].as_str().and(i["place"].as_str()).map(str::to_owned),
            doubt: i["doubt"].as_bool().unwrap_or(false),
            from: i["box"].as_str().map(str::to_owned),
            hand: false,
            fell: false,
        }));
    }
    for b in boxes {
        // The fabricator shows one gem as one millionth of an SCU.
        let loose = GEMS.contains(b.material.as_str());
        all.push(Lot {
            quality: b.quality.filter(|q| *q > 0),
            amount: if loose { b.amount as f64 } else { b.amount as f64 / PART },
            loose,
            boxes: 0,
            place: place(&b.place),
            at: b.at,
            name: b.material,
            inside: Some(b.name),
            doubt: b.doubt,
            from: Some(b.id),
            hand: false,
            fell: false,
        });
    }
    all
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    quality: u32,
    amount: f64,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    /// None of it takes it off the list.
    Want { id: String, n: u32, q: u32 },
    Made {
        id: String,
        n: u32,
        uses: Vec<Use>,
        #[serde(default)]
        place: String,
    },
    At { place: String },
    Undo { at: i64 },
    /// All the qualities of what one lot was read without. None clears them.
    Grade { name: String, place: String, id: Option<String>, list: Vec<Part> },
}
impl Bench {
    /// What every craft took: material, quality and when.
    pub fn used(&self) -> Vec<(String, u32, i64)> {
        let book = self.book.lock().unwrap();
        let all = book.made.iter().flat_map(|m| m.uses.iter().map(move |u| (u, m.at)));
        all.filter_map(|(u, at)| Some((u.name.clone(), u.quality?, at))).collect()
    }
    pub fn open(mock: bool) -> Self {
        Self::at((!mock).then(|| ".local/crafting-live.json".to_owned()))
    }
    fn at(path: Option<String>) -> Self {
        let book = path.as_ref().map(crate::store::get).unwrap_or_default();
        Self { path, book: Mutex::new(book), lacks: Default::default() }
    }
    /// Everything went to one station in a patch, and its qualities with it.
    pub fn deliver(&self, place: &str, now: i64) -> std::io::Result<()> {
        let mut book = self.book.lock().unwrap();
        if book.grades.iter().all(|g| g.place == place) {
            return Ok(());
        }
        let mut next = book.clone();
        for g in &mut next.grades {
            // The crafts are known by the old station, so they come off now.
            let lot = Lot::at(&g.name, &g.place, g.from.clone());
            g.amount -= used(&book.made, &lot, g.quality, g.since, now) as f64 / PART;
            (g.place, g.since) = (place.into(), now);
        }
        next.grades.retain(|g| g.amount > 0.);
        self.save(&next)?;
        *book = next;
        Ok(())
    }
    fn grade(&self, found: &[Lot], (name, place, from): (String, String, Option<String>), list: Vec<Part>) -> Result<(), StatusCode> {
        let mut book = self.book.lock().unwrap();
        let mine = |l: &&Lot| l.name == name && l.place == place && l.from == from;
        let lot = found.iter().filter(mine).filter(|l| l.quality.is_none()).max_by_key(|l| l.at).ok_or(StatusCode::NOT_FOUND)?;
        // What is there now, less what was crafted since it was read.
        let mut now = graded(found.to_vec(), &book.grades, &book.made);
        spend(&mut now, &book.made);
        let most: i64 = now.iter().filter(mine).filter(|l| l.hand || l.quality.is_none()).map(|l| whole(l.amount)).sum();
        let wrong = |p: &Part| {
            let n = p.amount;
            !n.is_finite() || !(0. ..=100_000.).contains(&n) || whole(n) < 1 || (lot.loose && n.fract() != 0.) || !(1..=1000).contains(&p.quality)
        };
        if list.len() > 12 || list.iter().any(wrong) || list.iter().map(|p| whole(p.amount)).sum::<i64>() > most {
            return Err(StatusCode::BAD_REQUEST);
        }
        let mut parts: BTreeMap<u32, i64> = BTreeMap::new();
        for p in &list {
            *parts.entry(p.quality).or_default() += whole(p.amount);
        }
        // What was crafted of it since is taken off again each time, so it has
        // to be in what was there before.
        let since: BTreeSet<u32> = book.made.iter().flat_map(|m| &m.uses).filter_map(|u| u.quality).collect();
        for q in since {
            let read: i64 = found.iter().filter(mine).filter(|l| l.quality == Some(q)).map(|l| whole(l.amount)).sum();
            let gone = used(&book.made, lot, q, lot.at, i64::MAX) - read;
            if gone > 0 {
                *parts.entry(q).or_default() += gone;
            }
        }
        let mut next = book.clone();
        next.grades.retain(|g| !g.of(lot));
        next.grades.extend(parts.into_iter().map(|(quality, n)| Grade {
            name: name.clone(),
            place: place.clone(),
            from: from.clone(),
            quality,
            amount: n as f64 / PART,
            since: lot.at,
        }));
        self.save(&next).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        *book = next;
        Ok(())
    }
    fn edit(&self, edit: Edit, now: i64) -> Result<(), StatusCode> {
        let mut book = self.book.lock().unwrap();
        let mut next = book.clone();
        let known = |id: &str| TABLE["items"][id].is_u64().then_some(()).ok_or(StatusCode::NOT_FOUND);
        match edit {
            Edit::Want { id, n: 0, .. } => {
                next.wants.remove(&id);
            }
            Edit::Want { id, n, q } => {
                known(&id)?;
                if n > MANY || q > 1000 {
                    return Err(StatusCode::BAD_REQUEST);
                }
                next.wants.insert(id, Want { n, q });
                if next.wants.len() > MOST {
                    return Err(StatusCode::CONFLICT);
                }
            }
            Edit::At { place } if place.len() > 80 => return Err(StatusCode::BAD_REQUEST),
            Edit::At { place } => next.at = place,
            Edit::Made { id, n, uses, place } => {
                known(&id)?;
                let wrong = |u: &Use| {
                    !u.amount.is_finite() || !(0. ..=100_000.).contains(&u.amount) || u.name.len() > 80
                };
                if !(1..=MANY).contains(&n) || uses.is_empty() || uses.len() > 40 || place.len() > 80 || uses.iter().any(wrong) {
                    return Err(StatusCode::BAD_REQUEST);
                }
                // The time tells crafts apart.
                let at = next.made.last().map_or(now, |m| now.max(m.at + 1));
                if let Some(want) = next.wants.get_mut(&id) {
                    want.n = want.n.saturating_sub(n);
                    if want.n == 0 {
                        next.wants.remove(&id);
                    }
                }
                next.made.push(Made { at, id, n, uses, place });
                let extra = next.made.len().saturating_sub(KEPT);
                next.made.drain(..extra);
            }
            Edit::Undo { at } => next.made.retain(|m| m.at != at),
            // Needs what is there, so `grade` does it.
            Edit::Grade { .. } => return Err(StatusCode::BAD_REQUEST),
        }
        self.save(&next).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        *book = next;
        Ok(())
    }
    fn save(&self, book: &Book) -> std::io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        crate::store::put(path, serde_json::to_vec(book)?)
    }
    /// Whether the build list still lacks what a scanned rock holds.
    pub fn lacks(&self, rock: &str) -> bool {
        let name = rock.split(" × ").next().unwrap_or_default().trim_end_matches(" (small)");
        let name = if name == "Ice" { "Pressurized Ice" } else { name };
        self.lacks.lock().unwrap().contains(name)
    }
    fn view(&self, mut stock: Vec<Lot>) -> Value {
        let book = self.book.lock().unwrap().clone();
        // Each station with its amount of material and when it was read.
        let mut stations: BTreeMap<String, (f64, Option<i64>)> = BTreeMap::new();
        for lot in stock.iter().filter(|l| !l.loose) {
            let one = stations.entry(lot.place.clone()).or_default();
            *one = (one.0 + lot.amount, one.1.max(lot.from.is_none().then_some(lot.at)));
        }
        let most = || stations.iter().max_by(|a, b| a.1.0.total_cmp(&b.1.0)).map(|(name, _)| name.clone());
        let at = Some(book.at.clone()).filter(|p| stations.contains_key(p)).or_else(most).unwrap_or_default();
        let scanned = stations.get(&at).and_then(|s| s.1);
        // A scan has the storage as it is now. A box has it once entered again.
        let entered: Vec<_> = stock.iter().filter(|l| l.from.is_some()).map(|l| (l.from.clone(), l.at)).collect();
        let fresh = |m: &&Made| {
            stations.iter().any(|(name, s)| m.covers(name) && Some(m.at) > s.1)
                || m.uses.iter().any(|u| entered.iter().any(|(id, at)| *id == u.from && m.at > *at))
        };
        spend(&mut stock, &book.made);
        let short = lacking(&book.wants, &stock, &at);
        *self.lacks.lock().unwrap() =
            short.iter().filter(|s| whole(s.have + s.away) < whole(s.need)).map(|s| s.name.clone()).collect();
        // Crafts from before the last scan are in it already.
        let made: Vec<_> = book.made.iter().rev().filter(fresh).take(20).collect();
        let names: Vec<_> = stations.keys().collect();
        json!({"stock":stock,"wants":book.wants,"made":made,"short":short,"scanned":scanned,"at":at,"stations":names})
    }
}
/// Made-up materials for the simulator.
fn sample() -> (Vec<Material>, Vec<Value>) {
    let m = |name: &str, quality: u32, amount: u64, boxes: u32| Material {
        place: "3723364946".into(),
        name: name.into(),
        quality: Some(quality),
        amount,
        boxes,
        at: 1_790_000_000_000,
    };
    let i = |name: &str, n: u32, section: &str| {
        json!({"name":name,"n":n,"place":"Levski","unread":0,"at":1_790_000_000_000_i64,"section":section})
    };
    (
        vec![
            m("Iron", 500, 2400, 5),
            m("Iron", 874, 60, 1),
            m("Aslarite", 612, 50, 1),
            m("Laranite", 500, 900, 2),
            m("Corundum", 500, 400, 1),
            m("Copper", 593, 700, 1),
            m("Tungsten", 500, 30, 1),
            m("Hephaestanite", 896, 200, 1),
            m("Aluminum", 500, 20, 1),
            Material { place: "1105811199".into(), ..m("Aluminum", 500, 10, 1) },
        ],
        vec![
            i("Aphorite", 105, "Other"),
            i("Dolivine", 1, "Other"),
            i("BR-2 Shotgun", 3, "Weapons"),
            i("Arclight Pistol", 4, "Weapons"),
            i("CF-447 Rhino Repeater", 2, "Components"),
        ],
    )
}
/// The materials with the qualities the player entered, and the other items.
fn owned(app: &App) -> (Vec<Lot>, Vec<Value>) {
    let (stock, items) = found(app);
    let book = app.bench.book.lock().unwrap();
    (graded(stock, &book.grades, &book.made), items)
}
fn found(app: &App) -> (Vec<Lot>, Vec<Value>) {
    let (materials, items, boxes, places) = if app.feed.simulated {
        let (materials, items) = sample();
        let one = Inside {
            id: "1".into(),
            name: "Red box".into(),
            place: "3723364946".into(),
            material: "Torite".into(),
            quality: Some(944),
            amount: 125_000,
            n: 0,
            at: 1_790_000_000_000,
            doubt: true,
        };
        (materials, items, vec![one], json!({"3723364946":"Levski","1105811199":"Orison"}))
    } else {
        let found = app.scan.found();
        let view = app.inventory.view(&found);
        let mut items = inventory::owned(&view);
        for f in found.iter().filter(|f| !f.grades.is_empty()) {
            let grades: Vec<_> = f.grades.iter().rev().collect();
            let here = |i: &&mut Value| i["name"] == f.name.as_str() && i["place"] == view["places"][&f.place];
            items.iter_mut().filter(here).for_each(|i| i["grades"] = json!(grades));
        }
        // What is in a box is at the box's station.
        for b in view["boxes"].as_array().into_iter().flatten().filter(|b| b["station"].is_string() && b["aboard"].is_null()) {
            for i in items.iter_mut().filter(|i| i["place"] == b["name"]) {
                i["station"] = b["station"].clone();
                i["box"] = b["id"].clone();
                i["doubt"] = (!b["carried"].is_null() || !b["loaded"].is_null()).into();
            }
        }
        let mut materials = app.scan.materials();
        let mut boxes = app.inventory.inside();
        boxes.extend(app.inventory.shift(&mut materials, &app.scan.kinds(), false));
        (materials, items, boxes, app.inventory.stations())
    };
    let name = |id: &str| places[id].as_str().map_or_else(|| "Unnamed place".into(), str::to_owned);
    (lots(materials, &items, boxes, name), items)
}
fn view(app: &App) -> Value {
    let (stock, items) = owned(app);
    let mut view = app.bench.view(stock);
    view["items"] = items.into();
    view["have"] = json!(app.blueprints.owned());
    view
}
/// What is owned, less what was crafted since: the materials with the gems, and
/// the other items.
pub fn stock(app: &App) -> (Vec<Value>, Vec<Value>) {
    let (mut stock, mut items) = owned(app);
    items.retain(|i| !i["name"].as_str().is_some_and(|n| GEMS.contains(n)));
    spend(&mut stock, &app.bench.book.lock().unwrap().made);
    (stock.iter().map(|l| json!(l)).collect(), items)
}
pub async fn table(asked: HeaderMap) -> Response {
    static SENT: LazyLock<Fixed> = LazyLock::new(|| Fixed::of(&TABLE));
    SENT.answer(&asked)
}
#[derive(Deserialize)]
pub struct Ask {
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
}
fn answer(app: &App, control: bool, seen: Option<&str>) -> Response {
    let mut view = view(app);
    view["control"] = control.into();
    let mark = crate::fixed::mark(&view);
    if seen == Some(&mark) {
        return StatusCode::NO_CONTENT.into_response();
    }
    view["mark"] = mark.into();
    Json(view).into_response()
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(ask): Query<Ask>,
) -> Response {
    answer(&app, access.control, ask.seen.as_deref())
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let edit = match edit {
        Edit::Grade { name, place, id, list } => {
            app.bench.grade(&found(&app).0, (name, place, id), list)?;
            return Ok(answer(&app, true, None));
        }
        Edit::Made { id, n, uses, place } => {
            let mut stock = owned(&app).0;
            spend(&mut stock, &app.bench.book.lock().unwrap().made);
            Edit::Made { id, n, uses: split(uses, &stock, &place), place }
        }
        other => other,
    };
    app.bench.edit(edit, earnings::now())?;
    Ok(answer(&app, true, None))
}
/// Keeps what the list lacks up to date for the rocks named over the game,
/// also with no page open.
pub fn start(app: Arc<App>) {
    tokio::spawn(async move {
        loop {
            let busy = !app.bench.book.lock().unwrap().wants.is_empty();
            if busy {
                let app = app.clone();
                let _ = tokio::task::spawn_blocking(move || view(&app)).await;
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{blueprints, handins};
    fn lot(name: &str, quality: Option<u32>, amount: f64) -> Lot {
        Lot { quality, amount, boxes: 1, at: 100, ..Lot::at(name, "Levski", None) }
    }
    fn wants(list: &[(&str, u32, u32)]) -> BTreeMap<String, Want> {
        list.iter().map(|(id, n, q)| ((*id).into(), Want { n: *n, q: *q })).collect()
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn gems_have_the_quality_the_scan_read() {
        let gems = |n: i64| {
            let items = [json!({"name":"Carinite","n":n,"place":"Levski","at":5,"grades":[[554, 1], [500, 9]]})];
            lots(vec![], &items, vec![], |_| String::new()).into_iter().map(|l| (l.quality, l.amount)).collect::<Vec<_>>()
        };
        assert_eq!(gems(10), [(Some(554), 1.), (Some(500), 9.)]);
        // Two came since, and nobody knows how good those are.
        assert_eq!(gems(12), [(Some(554), 1.), (Some(500), 9.), (None, 2.)]);
        assert_eq!(gems(4), [(Some(554), 1.), (Some(500), 3.)]);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn qualities_entered_by_hand() {
        let bench = Bench::at(None);
        let gem = |n: f64, at| Lot { loose: true, boxes: 0, at, ..lot("Carinite", None, n) };
        let key = || ("Carinite".to_owned(), "Levski".to_owned(), None);
        let set = |found: &[Lot], list: &[(u32, f64)]| {
            bench.grade(found, key(), list.iter().map(|(quality, amount)| Part { quality: *quality, amount: *amount }).collect())
        };
        let now = |found: &[Lot]| {
            let book = bench.book.lock().unwrap();
            let mut stock = graded(found.to_vec(), &book.grades, &book.made);
            spend(&mut stock, &book.made);
            stock.iter().map(|l| (l.quality, l.amount, l.fell)).collect::<Vec<_>>()
        };
        let craft = |at, quality, amount| {
            let uses = vec![Use { name: "Carinite".into(), quality, amount, from: None }];
            bench.edit(Edit::Made { id: colossus().into(), n: 1, uses, place: "Levski".into() }, at).unwrap();
        };
        let old = [gem(100., 100), lot("Iron", Some(500), 1.)];
        let iron = (Some(500), 1., false);
        // Part of it. The rest stays unknown, and what was read is left alone.
        set(&old, &[(900, 60.), (700, 10.)]).unwrap();
        assert_eq!(now(&old), [(Some(900), 60., false), (Some(700), 10., false), (None, 30., false), iron]);
        assert!(set(&old, &[(900, 101.)]).is_err() && set(&old, &[(0, 1.)]).is_err() && set(&old, &[(900, 1.5)]).is_err());
        assert!(bench.grade(&old, ("Iron".into(), "Levski".into(), None), vec![]).is_err());
        // A craft takes the one it used, before and after the next scan.
        craft(200, Some(900), 20.);
        assert_eq!(now(&old)[0], (Some(900), 40., false));
        assert_eq!(now(&[gem(80., 300)]), [(Some(900), 40., false), (Some(700), 10., false), (None, 30., false)]);
        // Saving what the page shows changes nothing, also after a craft.
        set(&old, &[(900, 40.), (700, 10.)]).unwrap();
        assert_eq!(now(&old)[..3], [(Some(900), 40., false), (Some(700), 10., false), (None, 30., false)]);
        assert_eq!(now(&[gem(80., 300)])[0], (Some(900), 40., false));
        // More of it is unknown. Less comes off the unknown, then off the lowest.
        assert_eq!(now(&[gem(95., 300)])[2], (None, 45., false));
        assert_eq!(now(&[gem(45., 300)]), [(Some(900), 40., true), (Some(700), 5., true)]);
        // A patch takes it to another station.
        bench.deliver("Orison", 300).unwrap();
        assert_eq!(now(&[gem(80., 300)]), [(None, 80., false)]);
        assert_eq!(now(&[Lot { place: "Orison".into(), ..gem(80., 300) }])[0], (Some(900), 40., false));
        bench.deliver("Levski", 300).unwrap();
        let new = [gem(80., 300)];
        set(&new, &[]).unwrap();
        assert_eq!(now(&new), [(None, 80., false)]);
        // The build list takes a quality entered by hand as any other.
        set(&new, &[(900, 80.)]).unwrap();
        let book = bench.book.lock().unwrap();
        assert_eq!(graded(new.to_vec(), &book.grades, &book.made)[0].quality, Some(900));
    }
    // Agricium 0.35, Tungsten 0.14 and Beryl 0.14 SCU.
    fn colossus() -> &'static str {
        blueprints::items().iter().find(|i| i["name"] == "Colossus").unwrap()["id"].as_str().unwrap()
    }
    #[test]
    fn every_blueprint_has_a_recipe() {
        for i in blueprints::items() {
            let id = i["id"].as_str().unwrap();
            assert!(!needs(id, &|_| false).is_empty(), "{id}");
        }
        // A part that takes one of two asks for the one at hand, and a recipe
        // that takes two of its three parts for the two at hand.
        let named = |has: &[&str], recipe: usize| -> Vec<&'static str> {
            let id = TABLE["items"].as_object().unwrap().iter().find(|(_, n)| n.as_u64() == Some(recipe as u64));
            needs(id.unwrap().0, &|n| has.contains(&n.0)).iter().map(|n| n.0).collect()
        };
        let recipes = TABLE["recipes"].as_array().unwrap();
        if let Some(two) = recipes.iter().position(|r| r["parts"].as_array().is_some_and(|p| p.iter().any(|p| p["any"][1].is_object()))) {
            let part = recipes[two]["parts"].as_array().unwrap().iter().find(|p| p["any"][1].is_object()).unwrap();
            let (first, second) = (part["any"][0]["name"].as_str().unwrap(), part["any"][1]["name"].as_str().unwrap());
            assert!(named(&[], two).contains(&first));
            assert!(named(&[second], two).contains(&second) && !named(&[second], two).contains(&first));
        }
        if let Some(some) = recipes.iter().position(|r| r["pick"].as_u64().is_some_and(|n| (n as usize) < r["parts"].as_array().unwrap().len())) {
            let parts: Vec<&str> = recipes[some]["parts"].as_array().unwrap().iter().filter_map(|p| p["any"][0]["name"].as_str()).collect();
            let pick = recipes[some]["pick"].as_u64().unwrap() as usize;
            let last = &parts[parts.len() - pick..];
            assert_eq!(named(&[], some), parts[..pick]);
            assert_eq!(named(last, some), last);
        }
        assert_eq!(&TABLE["version"], blueprints::version());
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn the_best_is_left_for_what_asks_for_it() {
        let stock = [lot("Agricium", Some(500), 0.35), lot("Agricium", Some(667), 0.2), lot("Tungsten", None, 5.)];
        let list = lacking(&wants(&[(colossus(), 1, 0)]), &stock, "Levski");
        let of = |name: &str| list.iter().find(|s| s.name == name).unwrap();
        assert_eq!((of("Agricium").have, of("Tungsten").have, of("Beryl").have), (0.35, 0.14, 0.));
        // A floor leaves out poorer boxes and those of unknown quality.
        let list = lacking(&wants(&[(colossus(), 1, 600)]), &stock, "Levski");
        let of = |name: &str| list.iter().find(|s| s.name == name).unwrap();
        // 0.2 of the 0.35 is no use, as a part takes one quality.
        assert_eq!((of("Agricium").have, of("Tungsten").have), (0., 0.));
        assert_eq!(of("Agricium").bits, [Bit { quality: Some(667), left: 0.2 }]);
        // Two of it need twice as much.
        assert_eq!(lacking(&wants(&[(colossus(), 2, 0)]), &[], "")[0].need, 0.7);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_craft_comes_off_until_the_next_scan() {
        let bench = Bench::at(None);
        let used = |amount| vec![Use { name: "Agricium".into(), quality: Some(500), amount, from: None }];
        bench.edit(Edit::Want { id: colossus().into(), n: 2, q: 0 }, 1).unwrap();
        bench.edit(Edit::Made { id: colossus().into(), n: 1, uses: used(0.35), place: String::new() }, 200).unwrap();
        let view = bench.view(vec![lot("Agricium", Some(500), 1.), lot("Agricium", Some(667), 1.)]);
        assert_eq!((&view["stock"][0]["amount"], &view["stock"][1]["amount"]), (&json!(0.65), &json!(1.)));
        assert_eq!((&view["wants"][colossus()]["n"], view["made"].as_array().unwrap().len()), (&json!(1), 1));
        assert!(bench.lacks("Beryl × 3") && bench.lacks("Beryl (small) × 2") && !bench.lacks("Agricium × 3"));
        // Scanned after the craft: it is in the new amounts already.
        let mut later = lot("Agricium", Some(500), 1.);
        later.at = 300;
        let view = bench.view(vec![later]);
        assert_eq!((&view["stock"][0]["amount"], &view["made"]), (&json!(1.), &json!([])));
        bench.edit(Edit::Undo { at: 200 }, 400).unwrap();
        assert_eq!(bench.view(vec![lot("Agricium", Some(500), 1.)])["stock"][0]["amount"], 1.);
        // More used than there was leaves none, not less than none.
        bench.edit(Edit::Made { id: colossus().into(), n: 1, uses: used(5.), place: String::new() }, 500).unwrap();
        assert_eq!(bench.view(vec![lot("Agricium", Some(500), 1.)])["stock"], json!([]));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn only_the_station_picked_counts() {
        let bench = Bench::at(None);
        let far = |amount| Lot { place: "Orison".into(), at: 300, ..lot("Agricium", Some(500), amount) };
        let stock = || vec![lot("Agricium", Some(500), 1.), far(0.2)];
        let short = |view: &Value| {
            let one = view["short"].as_array().unwrap().iter().find(|s| s["name"] == "Agricium").unwrap().clone();
            (one["have"].as_f64().unwrap(), one["away"].as_f64().unwrap())
        };
        bench.edit(Edit::Want { id: colossus().into(), n: 1, q: 0 }, 1).unwrap();
        let view = bench.view(stock());
        assert_eq!((&view["at"], &view["scanned"], short(&view)), (&json!("Levski"), &json!(100), (0.35, 0.)));
        bench.edit(Edit::At { place: "Orison".into() }, 1).unwrap();
        let view = bench.view(stock());
        assert_eq!((&view["at"], &view["scanned"], short(&view)), (&json!("Orison"), &json!(300), (0., 0.35)));
        // It has to be moved, not mined.
        assert!(!bench.lacks("Agricium × 3"));
        // A craft at one leaves the other alone, though that one was read later.
        let uses = vec![Use { name: "Agricium".into(), quality: Some(500), amount: 0.35, from: None }];
        let made = Edit::Made { id: colossus().into(), n: 1, uses, place: "Levski".into() };
        bench.edit(made, 200).unwrap();
        let view = bench.view(stock());
        assert_eq!((&view["stock"][0]["amount"], &view["stock"][1]["amount"]), (&json!(0.65), &json!(0.2)));
        assert_eq!(view["made"].as_array().unwrap().len(), 1);
        // A station with nothing left in it gives way to the fullest.
        assert_eq!(bench.view(vec![lot("Agricium", Some(500), 1.)])["at"], "Levski");
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_box_counts_at_its_station() {
        let bench = Bench::at(None);
        let boxed = |amount| Lot { inside: Some("Red".into()), from: Some("7".into()), ..lot("Agricium", Some(500), amount) };
        // One quality adds up from the storage and the box: 0.2 and 0.2 for 0.35.
        let list = lacking(&wants(&[(colossus(), 1, 0)]), &[lot("Agricium", Some(500), 0.2), boxed(0.2)], "Levski");
        assert_eq!(list.iter().find(|s| s.name == "Agricium").unwrap().have, 0.35);
        // The storage gives first, and a scan after it leaves the box as it was.
        let uses = vec![Use { name: "Agricium".into(), quality: Some(500), amount: 0.35, from: None }];
        let uses = split(uses, &[boxed(0.2), lot("Agricium", Some(500), 0.2)], "Levski");
        assert_eq!(uses.iter().map(|u| (u.amount, u.from.as_deref())).collect::<Vec<_>>(), [(0.2, None), (0.15, Some("7"))]);
        bench.edit(Edit::Made { id: colossus().into(), n: 1, uses, place: "Levski".into() }, 200).unwrap();
        let left = |view: &Value| -> Vec<f64> {
            view["stock"].as_array().unwrap().iter().map(|l| l["amount"].as_f64().unwrap()).collect()
        };
        let view = bench.view(vec![lot("Agricium", Some(500), 0.2), boxed(0.2)]);
        assert_eq!((left(&view), &view["stock"][0]["box"]), (vec![0.05], &json!("Red")));
        let scanned = Lot { at: 300, ..lot("Agricium", Some(500), 1.) };
        let view = bench.view(vec![scanned.clone(), boxed(0.2)]);
        assert_eq!((left(&view), view["made"].as_array().unwrap().len()), (vec![1., 0.05], 1));
        // Entered again after the craft, the box has it already.
        let view = bench.view(vec![scanned, Lot { at: 400, ..boxed(0.05) }]);
        assert_eq!((left(&view), &view["made"]), (vec![1., 0.05], &json!([])));
        // A station known only from a box can be picked too.
        let view = bench.view(vec![Lot { at: 400, ..boxed(1.) }]);
        assert_eq!((&view["at"], &view["scanned"]), (&json!("Levski"), &Value::Null));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn refuses_nonsense() {
        let bench = Bench::at(None);
        let id = || colossus().to_owned();
        assert_eq!(bench.edit(Edit::Want { id: "no".into(), n: 1, q: 0 }, 1), Err(StatusCode::NOT_FOUND));
        assert_eq!(bench.edit(Edit::Want { id: id(), n: 100, q: 0 }, 1), Err(StatusCode::BAD_REQUEST));
        assert_eq!(bench.edit(Edit::Made { id: id(), n: 1, uses: vec![], place: String::new() }, 1), Err(StatusCode::BAD_REQUEST));
        let bad = vec![Use { name: "Iron".into(), quality: None, amount: f64::NAN, from: None }];
        assert_eq!(bench.edit(Edit::Made { id: id(), n: 1, uses: bad, place: String::new() }, 1), Err(StatusCode::BAD_REQUEST));
    }
    /// Writes what the two pages get, to look at them with real amounts:
    /// copy the `.local` files to a folder and name it in DOGLEG_COPY.
    #[test]
    #[ignore = "Reads a copy of this PC's own records"]
    fn local_records() {
        std::env::set_current_dir(std::env::var("DOGLEG_COPY").expect("a folder with .local")).unwrap();
        let stock = inventory::Stock::open(false);
        let scan = crate::scan::Scan::open(false);
        let items = stock.view(&scan.found());
        let owned = inventory::owned(&items);
        let place = |id: &str| items["places"][id].as_str().unwrap_or("Unnamed place").to_owned();
        let mut view = Bench::open(false).view(lots(scan.materials(), &owned, stock.inside(), place));
        let rest: Vec<Value> =
            owned.iter().filter(|i| !i["name"].as_str().is_some_and(|n| GEMS.contains(n))).cloned().collect();
        let cases = handins::cases(scan.cases(), &stock.stations());
        let all = handins::stock(view["stock"].as_array().unwrap(), &rest, &cases, &items["ships"]);
        let hand = json!({"stock":all,"goals":[],"paid":{},"prints":handins::prints(&blueprints::Library::open(false)),
            "ranks":crate::ranks::all(&crate::runs::Runs::open(false).events().0, &BTreeMap::new()),"closed":{},
            "opened":handins::opened(&crate::runs::Runs::open(false).events().0),
            "crafts":handins::crafts(&blueprints::Library::open(false))});
        view["items"] = owned.into();
        view["have"] = json!(blueprints::Library::open(false).owned());
        for (name, mut value) in [("inventory", items), ("crafting", view), ("handins", hand)] {
            value["control"] = true.into();
            value["mark"] = "copy".into();
            fs::write(format!("{name}.json"), value.to_string()).unwrap();
        }
    }
}
