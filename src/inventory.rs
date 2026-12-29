//! What the player put into and took out of each station's inventory. The game
//! logs every such request, but never what an inventory holds. So this is a
//! list of moves, and a count only where the player gave one to start from.
//! Reads the logs, and writes nothing to the game.
use crate::{App, cargo::{Kind, Material}, control::Access, drivers, game, earnings, handins, names, scan::Found, supplies};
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
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
    time::Duration,
};

const SAMPLE: &str = include_str!("../examples/inventory/Game.log.txt");
const CHUNK: u64 = 4 * 1024 * 1024;
/// Raised when the old logs hold something new to read.
const READING: u32 = 11;
/// How many moves of one item a display gets.
const RECENT: usize = 8;
/// How long after a box was listed at a freight elevator a stack that leaves
/// the station there could have gone into it.
const NEAR: i64 = 600_000;
/// How long a box counts as just opened.
const JUST: i64 = 180_000;
/// No stack in the game comes near this.
const MOST: i64 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum How {
    Move,
    /// The log does not say where a purchase goes. The shop reads the bag it
    /// went into right after. Otherwise it is taken to be in the inventory of
    /// the place it was made.
    Bought,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Move {
    at: i64,
    class: String,
    place: String,
    /// Above zero went in, below zero came out.
    n: i64,
    how: How,
}
/// A field such as ` Type[Move]`, by its text up to the bracket.
pub(crate) fn field<'a>(row: &'a str, key: &str) -> Option<&'a str> {
    Some(row.split_once(key)?.1.split_once(']')?.0)
}
/// The place in "<owner>:Location:<id>". Bags and ships are containers and
/// have no name in the log. The owner is never kept.
fn place(inventory: &str) -> Option<&str> {
    let (_, id) = inventory.split_once(":Location:")?;
    (!id.is_empty() && id != "0" && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}
/// A storage box goes by this and its number, where a station goes by its own.
const BOX: &str = "box-";
/// The same for a storage space in a ship.
const SHIP: &str = "ship-";
/// The same for a ship's cargo, by the name of the ship.
const HOLD: &str = "hold-";
/// How long the player is asked what a freight elevator brought up.
const ASKED: i64 = 86_400_000;
/// Bought into a bag the player wears, so not at any station.
const WORN: &str = "worn";
/// How soon after a purchase the shop reads the bag it went into, and how long
/// further purchases at the same screen go there too.
const BAGGED: i64 = 300;
const SPREE: i64 = 120_000;
/// Whether a place is a station, and not a box, a ship or a bag.
fn refinery(raw: &str) -> bool {
    raw.starts_with("RR_") || raw.ends_with("_Levski")
}
fn station(place: &str) -> bool {
    place.bytes().all(|b| b.is_ascii_digit())
}
/// The ship in the class of its storage space, such as "Prowler CoPilot" from
/// "PersonalStorage_ESPR_Prowler_CoPilot". None for anything else.
fn ship(class: &str) -> Option<String> {
    const MAKERS: [&str; 19] = [
        "aegs", "anvl", "argo", "banu", "cnou", "crus", "drak", "espr", "gama", "glsn", "grin", "krig", "misc", "mrai", "orig",
        "rsi", "tmbl", "vncl", "xian",
    ];
    let low = class.to_ascii_lowercase();
    let (at, len) = ["personal_storage", "personalstorage"].iter().find_map(|t| Some((low.find(t)?, t.len())))?;
    if !class.is_ascii() {
        return None;
    }
    let words: Vec<String> = [&class[..at], &class[at + len..]]
        .iter()
        .flat_map(|part| part.split(['_', '-']))
        .filter(|w| !w.is_empty() && *w != "Template" && !MAKERS.contains(&w.to_ascii_lowercase().as_str()))
        .map(|w| w[..1].to_ascii_uppercase() + &w[1..])
        .collect();
    let plain = class.len() <= 120 && class.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    // "PersonalStorage_Template-001" has a number and no ship.
    let unnamed = words.iter().all(|w| w.bytes().all(|b| b.is_ascii_digit()));
    plain.then(|| if unnamed { "Unnamed ship".into() } else { words.join(" ") })
}
/// A box the player can fill, such as a Stor*All.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Crate {
    /// Such as "8 SCU". Without one it could be a bag or a ship, and is not shown.
    size: String,
    /// When the game last listed it, how many stacks, and at which station.
    opened: Option<(i64, u32)>,
    /// When the player last opened it at a storage screen, which gives no number.
    seen: Option<i64>,
    station: Option<String>,
    /// When the game last listed nothing in it.
    empty: Option<i64>,
    /// When something last left it at a freight elevator. The log does not say what.
    carried: Option<i64>,
    /// When a stack last left the station right after this box was listed. The
    /// log does not say whether it went in here.
    loaded: Option<i64>,
    /// The ship the player was in when they last looked into it by hand.
    aboard: Option<(i64, String)>,
    /// How many stacks went in at a freight elevator and when. It names none.
    put: BTreeMap<i64, u32>,
    /// When the player last held something over it, and how much was in it then,
    /// in millionths of an SCU.
    used: Option<(i64, u64)>,
}
impl Crate {
    /// When something may have gone in or out that the log does not name, if
    /// that was after `since`.
    fn doubt(&self, since: Option<i64>) -> Option<i64> {
        self.carried.max(self.loaded).filter(|at| Some(*at) > since)
    }
    /// When the player last had it open, either way.
    fn last(&self) -> Option<i64> {
        self.seen.max(self.opened.map(|o| o.0))
    }
    /// What another log knows of the same box. The later of each stays.
    fn take(&mut self, new: &Crate) {
        if new.last() > self.last() {
            self.station.clone_from(&new.station);
        }
        self.opened = self.opened.max(new.opened);
        self.seen = self.seen.max(new.seen);
        if !new.size.is_empty() {
            self.size.clone_from(&new.size);
        }
        self.empty = self.empty.max(new.empty);
        self.carried = self.carried.max(new.carried);
        self.loaded = self.loaded.max(new.loaded);
        self.used = self.used.max(new.used);
        self.aboard = self.aboard.take().max(new.aboard.clone());
        for (at, n) in &new.put {
            let own = self.put.entry(*at).or_default();
            *own = (*own).max(*n);
        }
        while self.put.len() > 200 {
            self.put.pop_first();
        }
    }
    /// The ship it is on, unless it was listed at a station after that.
    fn ship(&self) -> Option<&(i64, String)> {
        self.aboard.as_ref().filter(|(at, _)| self.last().is_none_or(|l| l < *at))
    }
}
/// A material the player says is in a box. The log never lists what is inside.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Stack {
    name: String,
    quality: Option<u32>,
    /// In millionths of an SCU, the smallest the game shows.
    amount: u64,
    /// When it was entered, which also tells it from the others.
    at: i64,
}
/// A material in a storage box, for the fabricator, which reaches into boxes at
/// its own station.
pub struct Inside {
    /// The box's number, which stays when it is renamed.
    pub id: String,
    /// The box, by the name the player gave it.
    pub name: String,
    /// The station the box was last opened at.
    pub place: String,
    pub material: String,
    pub quality: Option<u32>,
    /// In millionths of an SCU.
    pub amount: u64,
    /// Boxes of it, or 0 when the player entered it.
    pub n: u32,
    pub at: i64,
    /// Something may have gone in or out since it was entered.
    pub doubt: bool,
}
/// The material and size of a box of it, by its class. The log names those only
/// when they are moved by hand: "Carryable_TBO_FL_1SCU_Commodity_Metal_Iron".
fn boxful(class: &str) -> Option<(String, u32)> {
    let (kind, name) = class.split_once("_Commodity_")?;
    // The group it is in, such as Metal, comes first.
    let name = name.split_once('_').map_or(name, |(_, name)| name).replace('_', " ");
    let size = kind.rsplit('_').next()?.strip_suffix("SCU")?;
    let size = if size == "Eighth" { 125 } else { size.parse::<u32>().ok()?.checked_mul(1000)? };
    Some((name, size))
}
/// The size in a box's class, such as "8 SCU". None for a bag or a ship.
fn size(class: &str) -> Option<String> {
    let (_, size) = class.split_once("_InventoryContainer_")?;
    (size.len() < 40)
        .then(|| size.strip_suffix("SCU").map_or_else(|| tidy(size), |n| format!("{n} SCU")))
}
/// The number in "<number>:Container:0".
fn holder(inventory: &str) -> Option<&str> {
    let (id, _) = inventory.split_once(":Container:")?;
    (id.len() > 1 && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}
fn item(class: &str) -> Option<String> {
    let class = names::class(class);
    let known = !matches!(class, "" | "NULL" | "NONE" | "Default")
        && !class.starts_with("Inventory_LocalAttach")
        && class.len() <= 120
        && class.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    known.then(|| class.to_owned())
}

/// Cargo the player says went on a ship. The log names nothing that a freight
/// elevator carries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Load {
    at: i64,
    ship: String,
    name: String,
    /// The station it came from.
    place: String,
    /// How many left the station.
    n: i64,
    /// How many of them the player says are off the ship again.
    #[serde(default)]
    off: i64,
}
/// The last time the player had a freight elevator bring something up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Raised {
    at: i64,
    place: String,
    /// The first ship the player got into after that.
    ship: Option<String>,
    /// What the player searched for at the elevator right before.
    sought: String,
}
/// The last time the player sent a freight elevator down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Lowered {
    at: i64,
    place: String,
    /// The classes the game named on the platform. It does so only for things
    /// that it has no SCU box for, and never says how many.
    named: BTreeSet<String>,
}
/// How long after its screen was opened an elevator that goes down is the
/// player's own. Those of others nearby are in the log too.
const SENT: i64 = 60_000;
/// How long a contract has to take what went down before the player is asked.
const TAKEN: i64 = 15_000;
/// Cargo that went from a ship into a station.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Landed {
    at: i64,
    name: String,
    place: String,
    n: i64,
}
/// Goods a contract took, once it was complete.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Handed {
    at: i64,
    name: String,
    n: i64,
}
/// The goods and how many of them in "Deliver 0/5 of Cryopod (Living Vanduul) to
/// Nyx - Pyro Jump Point". Goods by the SCU are worded otherwise.
fn delivery(text: &str) -> Option<(String, i64)> {
    let (count, rest) = text.strip_prefix("Deliver ")?.split_once(" of ")?;
    let n = count.split_once('/')?.1.parse().ok().filter(|n| (1..=MOST).contains(n))?;
    let name = rest.split_once(" to ")?.0.trim();
    (!name.is_empty()).then(|| (name.into(), n))
}
/// The goods and how many of them in "Need 0/50 of MG Scrip: ". Only Wikelo asks
/// this way, and takes them at the freight elevator of his station.
fn trade(text: &str) -> Option<(String, i64)> {
    let (count, name) = text.strip_prefix("Need ")?.split_once(" of ")?;
    let n = count.split_once('/')?.1.parse().ok().filter(|n| (1..=MOST).contains(n))?;
    let name = name.trim_end_matches([':', ' ']);
    (!name.is_empty()).then(|| (name.into(), n))
}
/// How long before a trade its goods can have come up from the station's storage.
const BROUGHT: i64 = 3_600_000;
/// How soon after a trade the game names what it gave.
const GIVEN: i64 = 60_000;
/// The ship the player got into last.
#[derive(Clone, Debug, Default)]
struct Visit {
    at: i64,
    /// The game's name for the ship.
    ship: String,
    /// A number from the ship itself, and when it was learned.
    hull: Option<(i64, u64)>,
    /// When the player got out, and whether that was away from a station.
    left: Option<(i64, bool)>,
}
/// The numbers of everything built into one ship lie this close together.
const HULL: u64 = 2000;
/// A reminder of gear left in a ship is news for this long.
const REMIND: i64 = 120_000;
/// Whether a storage space, such as "Prowler CoPilot", is of a ship the game
/// calls "Esperia Prowler Utility".
pub fn alike(space: &str, ship: &str) -> bool {
    let model = space.split(' ').next().unwrap_or_default();
    model != "Unnamed" && ship.split(' ').any(|w| w.eq_ignore_ascii_case(model))
}
fn close(id: &str, hull: u64) -> bool {
    id.parse::<u64>().is_ok_and(|id| id.abs_diff(hull) < HULL)
}
/// A ship of the player's that is no more, by the log.
#[derive(Clone, Debug)]
pub struct Gone {
    pub at: i64,
    /// Its number, where the log gives one.
    pub hull: Option<u64>,
    /// The game's name for it.
    pub ship: String,
    /// "was destroyed" and the like.
    pub why: &'static str,
    /// Whether the number is that very ship's.
    pub sure: bool,
}
impl Gone {
    fn said(&self) -> Value {
        json!({"at":self.at,"why":self.why})
    }
}
/// "2 Backpack, Rifle and 1 more" from the cards of a ship's storage spaces.
fn listing(cards: &[&Value]) -> String {
    let all: Vec<_> = cards.iter().filter_map(|c| c["items"].as_array()).flatten().collect();
    let one = |i: &&Value| {
        let name = i["name"].as_str().unwrap_or_default();
        if i["n"] == 1 { name.to_owned() } else { format!("{} {name}", i["n"]) }
    };
    let text = all.iter().take(3).map(|i| one(i)).collect::<Vec<_>>().join(", ");
    if all.len() > 3 { format!("{text} and {} more", all.len() - 3) } else { text }
}
/// Reads one session's log, line by line.
#[derive(Default)]
struct Reader {
    visit: Option<Visit>,
    /// Whether the ship is landed at a station.
    docked: bool,
    raised: Raised,
    lowered: Lowered,
    /// When and where the player last opened an elevator's screen, and the search.
    screen: Option<(i64, String, String)>,
    /// What the game named on the platform since it last moved.
    platform: BTreeSet<String>,
    /// Everything it ever named on one.
    shown: BTreeSet<String>,
    /// The ship the player got into last, and when.
    vessel: Option<(i64, String)>,
    /// What each delivery of a contract in progress asks for.
    promised: BTreeMap<(String, String), (String, i64)>,
    /// The same for a trade with Wikelo.
    needed: BTreeMap<(String, String), (String, i64)>,
    /// Which contract of the game's files each one accepted is.
    kinds: HashMap<String, String>,
    /// When and where something last came up from a station's storage.
    brought: Option<(i64, String)>,
    /// The last finished trade and where, until the game names what it gave.
    traded: Option<(i64, String, String)>,
    /// What the game says was earned, until the next line says where it is.
    earned: Option<String>,
    /// By contract and delivery, so reading a line twice changes nothing.
    handed: BTreeMap<String, Handed>,
    tag: String,
    offset: u64,
    here: Option<String>,
    /// The place id whose name the next lines give.
    unnamed: Option<String>,
    /// Requests the game has not answered, by number.
    asked: HashMap<String, Vec<Move>>,
    stored: HashMap<String, String>,
    buying: Option<Move>,
    /// By time and request, so reading a line twice changes nothing.
    moves: BTreeMap<String, Move>,
    places: BTreeMap<String, String>,
    supplies: supplies::Reader,
    /// Everything the game listed the contents of, by number.
    /// Storage boxes the player has open, with their size.
    opened: BTreeMap<String, String>,
    boxes: BTreeMap<String, Crate>,
    /// Storage spaces in ships, by number. The game names one each time it is opened.
    ships: BTreeMap<String, Crate>,
    /// The last purchase and its shop screen, until the shop reads a bag.
    bought: Option<(i64, String, String)>,
    /// The shop screen that last put a purchase in a bag, and when.
    bagged: Option<(String, i64)>,
    /// Storage boxes from earlier logs. A session need not name them again.
    known: BTreeSet<String>,
    /// The size and station of the box being opened. The next line with a number
    /// has its own.
    opening: Option<(String, Option<String>)>,
    /// The search or the later page a list is asked with, which hides things.
    part: bool,
}
impl Reader {
    /// The station, storage box or ship a request names.
    fn place(&self, inventory: &str) -> Option<String> {
        let known = |id: &&str| {
            self.known.contains(*id) || self.boxes.get(*id).is_some_and(|b| !b.size.is_empty())
        };
        let boxed = || holder(inventory).filter(known).map(|id| format!("{BOX}{id}"));
        let aboard = || holder(inventory).filter(|id| self.ships.contains_key(*id)).map(|id| format!("{SHIP}{id}"));
        place(inventory).map(str::to_owned).or_else(boxed).or_else(aboard)
    }
    fn boxed(&mut self, tag: &str, at: i64, rest: &str) {
        match tag {
            // At a freight elevator, this says what kind of container a number is.
            "Inventory Token Flow" => {
                if let Some((name, id)) = field(rest, " on Inventory[").and_then(|f| f.split_once(", "))
                    && let Some(size) = name.strip_suffix(id).and_then(|s| s.strip_suffix('_')).and_then(size)
                    && id.bytes().all(|b| b.is_ascii_digit())
                {
                    self.boxes.entry(id.into()).or_default().size.clone_from(&size);
                    if rest.starts_with("Requesting ") {
                        self.opened.insert(id.into(), size);
                    }
                }
                // Closed again.
                if let Some((_, id)) = field(rest, " on Entity[").and_then(|f| f.split_once(", ")).filter(|_| rest.starts_with("Relinquishing ")) {
                    self.opened.remove(id);
                }
                if let Some((name, id)) = field(rest, " on Inventory[").and_then(|f| f.split_once(", "))
                    && let Some(size) = ship(name.strip_suffix(id).map_or(name, |s| s.trim_end_matches('_')))
                    && id.bytes().all(|b| b.is_ascii_digit())
                {
                    let new = Crate { size, seen: Some(at), station: self.here.clone(), ..Default::default() };
                    if let Some(v) = self.visit.as_mut().filter(|v| v.left.is_none() && alike(&new.size, &v.ship)) {
                        v.hull = v.hull.or_else(|| Some((at, id.parse().ok()?)));
                    }
                    self.ships.insert(id.into(), new);
                }
            }
            // Looked into by hand. The log does not say where a box stands, only
            // which ship the player is in, or else which station.
            "Add Inventory Management Move" if field(rest, " Type[") == Some("QueryInventory") => {
                if let Some(id) = field(rest, " SourceInventory[").and_then(holder) {
                    if let Some(v) = self.visit.as_ref().filter(|v| v.left.is_none() && at >= v.at) {
                        self.boxes.entry(id.into()).or_default().aboard = Some((at, v.ship.clone()));
                    } else if let (Some(b), Some(here)) = (self.boxes.get_mut(id), &self.here) {
                        (b.seen, b.station) = (Some(at), Some(here.clone()));
                    }
                }
            }
            // At a storage screen, the kind comes first and the number after it.
            "Inventory Mgmt Request Queued" if field(rest, " Type[") == Some("OpenNestedInventory") => {
                let station = field(rest, " Source Inventory[").and_then(place).map(str::to_owned);
                self.opening = field(rest, " Source[").and_then(size).map(|size| (size, station));
            }
            "Query Inventory" => {
                if let Some((bought, key, screen)) = &self.bought
                    && (0..=BAGGED).contains(&(at - bought))
                    && field(rest, " Inventory[").and_then(holder).is_some()
                {
                    if let Some(m) = self.moves.get_mut(key) {
                        m.place = WORN.into();
                    }
                    self.bagged = Some((screen.clone(), at));
                    self.bought = None;
                }
                if let Some(id) = field(rest, " Inventory[").and_then(holder)
                    && let Some((size, station)) = self.opening.take()
                {
                    let b = self.boxes.entry(id.into()).or_default();
                    (b.size, b.seen, b.station) = (size, Some(at), station.or_else(|| self.here.clone()));
                }
            }
            "Player Inventory Request Complete" if field(rest, " Type[") == Some("OpenNestedInventory") => {
                self.opening = None;
            }
            // How full a box is while something is held over it.
            "OnDragInventoryItemModifyTarget" => {
                if let Some((from, to)) = rest.split_once(" | ")
                    && let Some(id) = field(to, "Target[").and_then(holder)
                    && field(from, "Source[").and_then(holder) != Some(id)
                    && let Some(used) = field(to, " UsedCapacity[").and_then(|n| n.parse::<f64>().ok())
                    && field(to, " Capacity[").and_then(|n| n.parse::<f64>().ok()).is_some_and(|n| n > 0.)
                    && used >= 0.
                {
                    let b = self.boxes.entry(id.into()).or_default();
                    b.used = Some((at, used as u64));
                    if used == 0. {
                        b.empty = Some(at);
                    }
                }
            }
            "InventoryManagement" => {
                if let Some(search) = field(rest, "Search Text:[") {
                    self.part = !search.is_empty();
                }
                if let Some(before) = field(rest, " HasPreviousPage[") {
                    self.part |= before != "0";
                }
                if let Some(n) = field(rest, " Inventory Result Item Count:[").and_then(|n| n.parse().ok())
                    && let Some(id) = field(rest, " Inventory[").and_then(holder)
                    && !self.part
                {
                    // At a freight elevator this comes before its kind, or without it.
                    let b = self.boxes.entry(id.into()).or_default();
                    (b.opened, b.station) = (Some((at, n)), self.here.clone());
                    if n == 0 {
                        b.empty = Some(at);
                    }
                }
            }
            _ if tag.ends_with("::RmTokenMoveItemStackResult") => {
                if let Some((_, from)) = rest.split_once("MoveItemStack Success - Moved from: ")
                {
                    if let Some(id) = holder(from) {
                        self.boxes.entry(id.into()).or_default().carried = Some(at);
                    } else {
                        let near = |b: &&mut Crate| b.opened.is_some_and(|(o, _)| (0..NEAR).contains(&(at - o)));
                        self.boxes.values_mut().filter(near).for_each(|b| b.loaded = Some(at));
                        // It goes into the one that is open.
                        let last = self.boxes.values_mut().max_by_key(|b| b.opened.map(|o| o.0));
                        if let Some(b) = last.filter(|b| b.opened.is_some_and(|(o, _)| at >= o && at - o < NEAR)) {
                            *b.put.entry(at).or_default() += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    /// Freight elevators, ships the player gets into, and finished deliveries.
    fn freight(&mut self, tag: &str, at: i64, row: &str, rest: &str) {
        if tag.ends_with("FreightElevatorUIProvider::FillUnstowRequest") {
            let place = rest.split_once(" Location: ").map(|(_, r)| r.split(' ').next().unwrap_or_default());
            if let Some(place) = place.filter(|p| !p.is_empty() && station(p)) {
                if !rest.contains(" Entities: 0,") {
                    self.brought = Some((at, place.into()));
                }
                let sought = self.screen.as_ref().filter(|(_, p, _)| p == place).map(|(_, _, s)| s.clone());
                self.raised = Raised { at, place: place.into(), ship: None, sought: sought.unwrap_or_default() };
            }
        } else if tag == "InventoryManagement" {
            if let Some(from) = rest.strip_prefix("Freight Inventory Grid Requesting Inventory[")
                && let Some(place) = from.split_once(']').and_then(|(id, _)| place(id))
                && let Some(search) = field(rest, "Search Text:[")
            {
                let search = search.chars().filter(|c| !c.is_control()).take(64).collect();
                self.screen = Some((at, place.into(), search));
            }
        } else if tag == "CargoSystemUtilities::FindBoxSize" {
            if let Some(class) = field(rest, "Item class [").and_then(item) {
                self.shown.insert(class.clone());
                self.platform.insert(class);
            }
        } else if tag.ends_with("::OnLoadingPlatformStateChanged") && rest.contains("_FreightElevator_") {
            let moved = |to: &str| rest.contains(&format!("state changed to {to}Platform"));
            if moved("Lowering")
                && let Some((_, place, _)) = self.screen.take_if(|(t, ..)| (0..SENT).contains(&(at - *t)))
            {
                self.lowered = Lowered { at, place, named: std::mem::take(&mut self.platform) };
            } else if moved("Raising") {
                self.platform.clear();
            }
        } else if tag == "CLocalMissionPhaseMarker::CreateMarker" {
            if let (Some(id), Some(kind)) = (field(rest, "missionId ["), field(rest, "contractDefinitionId[")) {
                self.kinds.insert(id.into(), kind.into());
            }
        } else if tag == "SHUDEvent_OnNotification" {
            self.earned = rest.split_once("notification \"You've earned: ").map(|(_, what)| what.trim().to_owned());
            match drivers::channel(row) {
                Some((true, ship)) => {
                    self.raised.ship.get_or_insert_with(|| ship.into());
                    self.vessel = Some((at, ship.into()));
                    self.visit = Some(Visit { at, ship: ship.into(), hull: None, left: None });
                }
                Some((false, ship)) => {
                    if let Some(v) = self.visit.as_mut().filter(|v| v.ship == ship) {
                        v.left = Some((at, !self.docked));
                    }
                }
                None => {}
            }
            let Some((text, meta)) = rest.split_once("notification \"").and_then(|(_, r)| r.split_once("\" [")) else {
                return;
            };
            let id = |key: &str| field(meta, key).filter(|id| !id.is_empty()).map(str::to_owned);
            let Some(contract) = id("MissionId: [") else { return };
            if let Some(goods) = text.strip_prefix("New Objective: ").and_then(delivery) {
                self.promised.insert((contract, id("ObjectiveId: [").unwrap_or_default()), goods);
            } else if let Some(goods) = text.strip_prefix("New Objective: ").and_then(trade) {
                self.needed.insert((contract, id("ObjectiveId: [").unwrap_or_default()), goods);
            }
        } else if tag == "MissionEnded" {
            // The wording of the notification changes with game versions.
            let after = |key: &str| rest.split_once(key).and_then(|(_, r)| r.split(' ').next());
            let Some(contract) = after(" mission_id ") else { return };
            let done = after(" mission_state ") == Some("MISSION_STATE_COMPLETED");
            for ((c, step), (name, n)) in self.promised.extract_if(.., |(c, _), _| c == contract) {
                if done {
                    self.handed.insert(format!("{c}/{step}"), Handed { at, name, n });
                }
            }
            let gone: Vec<_> = self.needed.extract_if(.., |(c, _), _| c == contract).collect();
            if let Some(here) = self.here.clone().filter(|_| done && !gone.is_empty()) {
                // Goods carried to the elevator by hand left their place before.
                let stored = self.brought.as_ref().is_some_and(|(t, p)| *p == here && (0..BROUGHT).contains(&(at - t)));
                for ((c, step), (name, n)) in gone.into_iter().filter(|_| stored) {
                    self.trade(format!("{c}/{step}"), at, &name, &here, -n);
                }
                self.traded = Some((at, contract.into(), here));
            }
        }
    }
    /// One side of a trade, by the name the game gives it.
    fn trade(&mut self, key: String, at: i64, name: &str, place: &str, n: i64) {
        self.moves.insert(key, Move { at, class: format!("={name}"), place: place.into(), n, how: How::Move });
    }
    /// Where the things are that the line before said were earned. Ships are at
    /// a ship terminal, and not in any storage.
    fn given(&mut self, row: &str) {
        let Some((at, rest)) = row.strip_prefix('<').and_then(|r| r.split_once("> ")) else { return };
        if !rest.trim_start().starts_with("Access it at ") {
            return;
        }
        let (Some(what), Some(at)) = (self.earned.take(), earnings::stamp(at)) else { return };
        if !rest.contains("Freight Elevator") {
            return;
        }
        let Some((_, contract, here)) = self.traded.take_if(|(t, ..)| (0..GIVEN).contains(&(at - *t))) else { return };
        // Several things are only counted, as in "21 rewards".
        let all = self.kinds.get(&contract).map(|id| handins::gives(id)).unwrap_or_default();
        let all = match what.strip_suffix(" rewards").and_then(|n| n.parse::<i64>().ok()) {
            Some(n) if all.iter().map(|g| g.1).sum::<i64>() == n => all,
            Some(_) => return,
            None => {
                let n = all.iter().find(|g| g.0 == what).map_or(1, |g| g.1);
                vec![(what, n)]
            }
        };
        for (i, (name, n)) in all.into_iter().enumerate() {
            self.trade(format!("{contract}/given-{i}"), at, &name, &here, n);
        }
    }
    fn observe(&mut self, row: &str) {
        self.given(row);
        if let Some((at, rest)) = row.strip_prefix('<').and_then(|r| r.split_once("> ")) {
            self.supplies.tick(at, rest);
        }
        let line = row.strip_prefix('<').and_then(|r| {
            // The game has no box for this item, which it counts as an error.
            r.split_once("> [Notice] <").or_else(|| r.split_once("> [Error] <").filter(|(_, r)| r.starts_with("CargoSystemUtilities::")))
        });
        let Some((at, rest)) = line else {
            return;
        };
        let Some((tag, rest)) = rest.split_once("> ") else {
            return;
        };
        if let Some(at) = earnings::stamp(at) {
            self.supplies.observe(at, tag, rest);
            self.boxed(tag, at, rest);
            self.freight(tag, at, row, rest);
        }
        match tag {
            // A drop has no request of its own in the queue, and no answer.
            "Add Inventory Management Move" if field(rest, " Type[") == Some("Drop") => {
                if let (Some(at), Some(n), Some(from), Some(class)) = (
                    earnings::stamp(at),
                    field(rest, "Request["),
                    field(rest, " SourceInventory[").and_then(|i| self.place(i)),
                    field(rest, " ItemClass[").and_then(item),
                ) {
                    let m = Move { at, class, place: from, n: -1, how: How::Move };
                    self.moves.insert(format!("{at}-{n}-drop"), m);
                }
            }
            "Update Inventory Location" => {
                self.docked = rest
                    .split_once(" Landing [")
                    .and_then(|(_, r)| field(r, "-> ["))
                    .is_some_and(|id| id != "0");
                self.here = rest
                    .split_once(". Location [")
                    .and_then(|(_, r)| field(r, "-> ["))
                    .filter(|id| *id != "0" && !id.is_empty())
                    .map(str::to_owned);
                self.unnamed = self.here.clone();
            }
            "RequestLocationInventory" => {
                if let (Some(id), Some(name)) = (self.unnamed.take(), field(rest, " Location["))
                    && !name.starts_with("INVALID")
                {
                    let name = name.chars().filter(|c| !c.is_control()).take(120).collect();
                    self.places.insert(id, name);
                }
            }
            "StoreItem" => {
                if let (Some(n), Some(class)) = (field(rest, "Request["), field(rest, " Class["))
                    && let Some(class) = item(class)
                {
                    self.stored.insert(n.into(), class);
                }
            }
            "Inventory Mgmt Request Queued" => {
                if let Some(at) = earnings::stamp(at) {
                    self.queue(at, rest);
                }
            }
            "Player Inventory Request Complete" => {
                let Some(n) = field(rest, "Request[") else {
                    return;
                };
                self.stored.remove(n);
                if let Some(moves) = self.asked.remove(n)
                    && field(rest, " Result[") == Some("Succeed")
                {
                    for (i, m) in moves.into_iter().enumerate() {
                        self.moves.insert(format!("{}-{n}-{i}", m.at), m);
                    }
                }
            }
            _ if tag.ends_with("::SendShopBuyRequest") => {
                self.buying = earnings::stamp(at).and_then(|at| {
                    Some(Move {
                        at,
                        class: item(field(rest, " itemName[")?)?,
                        place: self.here.clone()?,
                        n: amount(field(rest, " quantity[")?)?,
                        how: How::Bought,
                    })
                });
            }
            _ if tag.ends_with("::RmShopFlowResponse") => {
                if let Some(m) = self.buying.take()
                    && rest.contains(" result[Success] type[Buying]")
                {
                    let screen = field(rest, " kioskId[").unwrap_or_default().to_owned();
                    let key = format!("{}-shop", m.at);
                    let now = earnings::stamp(at).unwrap_or(m.at);
                    let more = self.bagged.as_ref().is_some_and(|(s, t)| *s == screen && now - t < SPREE);
                    let m = if more { Move { place: WORN.into(), ..m } } else { m };
                    if more {
                        self.bagged = Some((screen.clone(), now));
                    }
                    self.moves.insert(key.clone(), m);
                    self.bought = Some((now, key, screen));
                }
            }
            _ => {}
        }
    }
    fn queue(&mut self, at: i64, rest: &str) {
        let (Some(n), Some(kind), Some(from), Some(to)) = (
            field(rest, "Request["),
            field(rest, " Type["),
            field(rest, " Source Inventory["),
            field(rest, " Target Inventory["),
        ) else {
            return;
        };
        let (from, to) = (self.place(from), self.place(to));
        // Within one place, only the stacks change.
        if from == to {
            self.asked.remove(n);
            return;
        }
        let source = || Some((item(field(rest, " Source[")?)?, amount(field(rest, " amount[")?)?));
        let what = match kind {
            "Move" | "Stack" | "Split" => source(),
            // Taken in hand or put on, one at a time.
            "Interaction" => source().map(|(class, _)| (class, 1)),
            "Store" => self
                .stored
                .remove(n)
                .or_else(|| item(field(rest, " Item[")?))
                .map(|class| (class, 1)),
            _ => None,
        };
        let Some((class, count)) = what else { return };
        let moves = [(from, -count), (to, count)]
            .into_iter()
            .filter_map(|(place, n)| {
                Some(Move {
                    at,
                    class: class.clone(),
                    place: place?,
                    n,
                    how: How::Move,
                })
            })
            .collect();
        self.asked.insert(n.into(), moves);
    }
    /// Read what the log gained since the last call. A new session starts over.
    fn follow(&mut self, path: &Path) -> std::io::Result<()> {
        let mut file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        if len < 128 {
            return Ok(());
        }
        let tag = drivers::header(&mut file)?;
        if self.tag != tag || self.offset > len {
            *self = Self {
                tag,
                known: std::mem::take(&mut self.known),
                ..Default::default()
            };
        }
        while self.offset < len {
            file.seek(SeekFrom::Start(self.offset))?;
            let mut buf = vec![];
            (&mut file)
                .take((len - self.offset).min(CHUNK))
                .read_to_end(&mut buf)?;
            let Some(last) = buf.iter().rposition(|c| *c == b'\n') else {
                break;
            };
            for row in String::from_utf8_lossy(&buf[..=last]).lines() {
                self.observe(row);
            }
            self.offset += last as u64 + 1;
        }
        Ok(())
    }
}
fn amount(text: &str) -> Option<i64> {
    let n = text.parse::<f64>().ok()?;
    (n >= 1. && n <= MOST as f64).then_some(n as i64)
}

/// How many the player said there were, and when.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Count {
    n: i64,
    at: i64,
    /// Carried over a patch, not counted by hand.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    patch: bool,
    /// Stacks in it whose number did not read.
    #[serde(default, skip_serializing_if = "is_zero")]
    unread: usize,
}
fn is_zero(n: &usize) -> bool {
    *n == 0
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    moves: BTreeMap<String, Move>,
    /// The game's names of the places, by id.
    places: BTreeMap<String, String>,
    /// By place id and item class, as in `key`. An item no move ever named goes
    /// by "=" and its name.
    counts: BTreeMap<String, Count>,
    /// Finished session logs already read.
    read: BTreeSet<String>,
    reading: u32,
    supplies: supplies::Supplies,
    /// The start of the last patch the player was asked about.
    settled: i64,
    /// Storage boxes and the player's own names for them, by number.
    boxes: BTreeMap<String, Crate>,
    called: BTreeMap<String, String>,
    /// Storage spaces in ships, by number.
    ships: BTreeMap<String, Crate>,
    /// Materials the player says are in a box, by its number.
    inside: BTreeMap<String, Vec<Stack>>,
    /// Cargo on ships, oldest first.
    loads: Vec<Load>,
    raised: Raised,
    /// The time of the last one the player answered for.
    answered: i64,
    lowered: Lowered,
    /// The same for one that went down.
    unloaded: i64,
    landed: Vec<Landed>,
    /// Classes the game names on a platform.
    shown: BTreeSet<String>,
    vessel: Option<(i64, String)>,
    handed: BTreeMap<String, Handed>,
}
impl Book {
    /// How many of each load are still on their ship. A finished contract takes
    /// what it asked for from the oldest first.
    fn still(&self) -> Vec<i64> {
        let mut left: Vec<_> = self.loads.iter().map(|l| (l.n - l.off).max(0)).collect();
        let mut handed: Vec<_> = self.handed.values().collect();
        handed.sort_by_key(|h| h.at);
        for h in handed {
            let mut n = h.n;
            for (l, left) in self.loads.iter().zip(&mut left).filter(|(l, _)| l.name == h.name && l.at < h.at) {
                let took = n.min(*left);
                (n, *left) = (n - took, *left - took);
                debug_assert!(l.n >= *left);
            }
        }
        left
    }
    /// The cargo on each ship, shaped like the things in its storage. It is
    /// entered by the kind of ship, so a lost one only casts doubt on it.
    fn cargo(&self, gone: &[Gone]) -> Vec<Value> {
        let patch = self.supplies.upgraded();
        let mut ships: BTreeMap<&str, (i64, &str, BTreeMap<&str, (i64, i64)>)> = BTreeMap::new();
        for (l, left) in self.loads.iter().zip(self.still()).filter(|(l, left)| *left > 0 && Some(l.at) > patch) {
            let ship = ships.entry(&l.ship).or_default();
            (ship.0, ship.1) = (l.at, &l.place);
            let item = ship.2.entry(&l.name).or_default();
            *item = (item.0 + left, l.at);
        }
        let mut ships: Vec<_> = ships.into_iter().collect();
        ships.sort_by_key(|(_, s)| std::cmp::Reverse(s.0));
        let card = |(ship, (at, place, items)): (&str, (i64, &str, BTreeMap<&str, (i64, i64)>))| {
            let items: Vec<_> = items.iter().map(|(name, (n, at))| json!({"name":name,"n":n,"at":at})).collect();
            json!({"id":format!("{HOLD}{ship}"),"name":ship,"seen":at,"near":self.places.get(place).map(|p| title(Some(p))),
                "items":items,"newer":false,"cargo":true,
                "doubt":gone.iter().rev().find(|g| g.at > at && alike(ship, &g.ship)).map(Gone::said)})
        };
        ships.into_iter().map(card).collect()
    }
    /// The materials entered for a box since it was last seen empty.
    fn inside<'a>(&'a self, id: &str) -> impl Iterator<Item = &'a Stack> + use<'a> {
        let empty = self.boxes.get(id).and_then(|b| b.empty);
        self.inside.get(id).into_iter().flatten().filter(move |s| Some(s.at) > empty)
    }
    /// Whether those can have changed. A box of materials moved by hand has a
    /// line in the log, without its quality or amount.
    fn doubt(&self, id: &str) -> bool {
        let Some(first) = self.inside(id).map(|s| s.at).min() else { return false };
        let place = format!("{BOX}{id}");
        let moved = |m: &Move| m.place == place && m.at > first && m.class.contains("_Commodity_");
        self.boxes.get(id).is_some_and(|b| b.doubt(Some(first)).is_some()) || self.moves.values().any(moved)
    }
    /// What the moves left in each ship, newest first, and the same for ships
    /// that are no more. A major patch empties them all.
    fn aboard(&self, name: impl Fn(&str) -> String, gone: &[Gone]) -> (Vec<Value>, Vec<Value>) {
        let patch = self.supplies.upgraded();
        let mut left: BTreeMap<&str, BTreeMap<String, (i64, i64)>> = BTreeMap::new();
        let mut moves: Vec<_> =
            self.moves.values().filter_map(|m| Some((self.ships.get_key_value(m.place.strip_prefix(SHIP)?)?, m))).collect();
        moves.sort_by_key(|(_, m)| m.at);
        for ((id, b), m) in moves {
            if Some(m.at) > b.empty.max(patch) {
                let item = left.entry(id).or_default().entry(name(&m.class)).or_default();
                // It can hold things from before the first log.
                *item = ((item.0 + m.n).max(0), m.at);
            }
        }
        let mut ships: Vec<_> = left
            .into_iter()
            .filter_map(|(id, items)| {
                let b = &self.ships[id];
                let last = items.values().map(|i| Some(i.1)).max().flatten().max(b.seen);
                let after = || gone.iter().filter(|g| Some(g.at) > last);
                let lost = after().find(|g| g.sure && g.hull.is_some_and(|h| close(id, h))).map(Gone::said);
                let doubt = after().rev().find(|g| match g.hull {
                    Some(h) => !g.sure && close(id, h),
                    None => alike(&b.size, &g.ship),
                });
                let doubt = doubt.map(Gone::said).filter(|_| lost.is_none());
                let items: Vec<_> = items
                    .into_iter()
                    .filter(|(_, (n, _))| *n > 0)
                    .map(|(name, (n, at))| json!({"name":name,"n":n,"at":at}))
                    .collect();
                // Every ship has its own numbers, and a claim gives it new ones.
                let hull = id.parse().unwrap_or_default();
                let newer = b.size != "Unnamed ship"
                    && self.ships.iter().any(|(i, o)| !close(i, hull) && alike(&o.size, &b.size) && o.seen > b.seen);
                let near = b.station.as_ref().and_then(|s| self.places.get(s)).map(|raw| title(Some(raw)));
                (!items.is_empty())
                    .then(|| (b.seen, json!({"id":id,"name":b.size,"seen":b.seen,"near":near,"items":items,"newer":newer,"lost":lost,"doubt":doubt})))
            })
            .collect();
        ships.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        ships.into_iter().map(|(_, v)| v).partition(|v| v["lost"].is_null())
    }
    /// What the player calls a storage box, or its size and the end of its number.
    fn called(&self, id: &str) -> String {
        self.called.get(id).cloned().unwrap_or_else(|| {
            let size = self.boxes.get(id).map_or("", |b| &b.size);
            format!("Stor-All {size} …{}", &id[id.len().saturating_sub(4)..])
        })
    }
}
/// Where a count starts from.
struct Start {
    n: i64,
    at: i64,
    unread: usize,
    from: &'static str,
}
/// Counts from before a patch the player has not answered for yet.
struct Patch {
    /// Such as "5.1", or the whole build for a hotfix.
    version: String,
    major: bool,
    at: i64,
    /// By item: how many in all places, stacks not read, whether it is wiped.
    items: BTreeMap<String, (i64, usize, bool)>,
    /// The place and item of each count.
    old: Vec<(String, String)>,
}
fn key(place: &str, class: &str) -> String {
    format!("{place}|{class}")
}
fn newer(new: &Raised, old: &Raised) -> bool {
    (new.at, new.ship.is_some()) > (old.at, old.ship.is_some())
}
/// Boxes that hold one thing each, as the scan counts them: by station and
/// name, how many and when they were read.
type Cases = BTreeMap<(String, String), (u32, i64)>;
pub struct Stock {
    path: Option<String>,
    book: Mutex<Book>,
    reader: Mutex<Reader>,
    /// Old logs still to read.
    left: Mutex<usize>,
    /// Names from the player's own game folder. The simulator has none.
    names: bool,
    /// Ships that are no more, from the log.
    gone: Mutex<Vec<Gone>>,
}
/// One box more or less of a material at a place.
fn tally(materials: &mut Vec<Material>, kind: &Kind, place: &str, by: i32) {
    let same = |m: &&mut Material| m.place == place && m.name == kind.name && m.quality == kind.quality;
    if let Some(m) = materials.iter_mut().find(same) {
        m.boxes = m.boxes.saturating_add_signed(by);
        m.amount = m.amount.saturating_add_signed(i64::from(by) * i64::from(kind.amount));
    } else if by > 0 {
        let (name, amount) = (kind.name.clone(), u64::from(kind.amount));
        materials.push(Material { place: place.into(), name, quality: kind.quality, amount, boxes: 1, at: kind.at });
    }
}
impl Stock {
    pub fn open(mock: bool) -> Self {
        if !mock {
            return Self::at(".local/inventory-live.json");
        }
        let stock = Self {
            path: None,
            book: Default::default(),
            reader: Default::default(),
            left: Mutex::new(0),
            names: false,
            gone: Mutex::new(vec![Gone { at: earnings::now() - 1_800_000, hull: None, ship: "Drake Clipper".into(), why: "was claimed on insurance", sure: false }]),
        };
        let mut reader = Reader::default();
        SAMPLE.lines().for_each(|row| reader.observe(row));
        let _ = stock.add(&reader, None);
        stock
    }
    pub(crate) fn at(path: &str) -> Self {
        // The player's counts are in it, so a damaged one is set aside, not lost.
        let mut book: Book = crate::store::get(path);
        if book.reading < READING {
            book.read.clear();
            book.reading = READING;
        }
        Self {
            path: Some(path.into()),
            book: Mutex::new(book),
            reader: Default::default(),
            left: Mutex::new(0),
            names: true,
            gone: Default::default(),
        }
    }
    /// Change a copy, write it, and keep it only when the write worked.
    fn edit(&self, change: impl FnOnce(&mut Book)) -> std::io::Result<()> {
        let mut book = self.book.lock().unwrap();
        let mut next = book.clone();
        change(&mut next);
        if let Some(path) = &self.path {
            let tmp = format!("{path}.tmp");
            fs::write(&tmp, serde_json::to_vec(&next)?)?;
            fs::rename(&tmp, path)?;
        }
        *book = next;
        Ok(())
    }
    /// Keep what a log told. `file` is the name of a finished one.
    fn add(&self, reader: &Reader, file: Option<String>) -> std::io::Result<()> {
        let fresh = {
            let book = self.book.lock().unwrap();
            file.is_some()
                || book.supplies.lacks(&reader.supplies.found)
                // A purchase moves to the bag once the shop reads it.
                || reader.moves.iter().any(|(k, m)| book.moves.get(k) != Some(m))
                || reader.ships.iter().any(|(id, new)| book.ships.get(id).is_none_or(|b| b.seen < new.seen))
                || reader.places.iter().any(|(id, n)| book.places.get(id) != Some(n))
                || newer(&reader.raised, &book.raised)
                || reader.lowered.at > book.lowered.at
                || !reader.shown.is_subset(&book.shown)
                || reader.vessel > book.vessel
                || reader.handed.keys().any(|k| !book.handed.contains_key(k))
                || reader.boxes.iter().any(|(id, new)| {
                    let mut b = book.boxes.get(id).cloned().unwrap_or_default();
                    b.take(new);
                    book.boxes.get(id) != Some(&b)
                })
        };
        if !fresh {
            return Ok(());
        }
        self.edit(|book| {
            for (k, m) in &reader.moves {
                book.moves.insert(k.clone(), m.clone());
            }
            for (id, name) in &reader.places {
                book.places.insert(id.clone(), name.clone());
            }
            for (id, new) in &reader.boxes {
                book.boxes.entry(id.clone()).or_default().take(new);
            }
            for (id, new) in &reader.ships {
                book.ships.entry(id.clone()).or_default().take(new);
            }
            if newer(&reader.raised, &book.raised) {
                book.raised = reader.raised.clone();
            }
            book.shown.extend(reader.shown.iter().cloned());
            if reader.lowered.at > book.lowered.at {
                let mut new = reader.lowered.clone();
                // Several trips are one question.
                if book.lowered.at > book.unloaded && book.lowered.place == new.place && new.at - book.lowered.at < ASKED {
                    new.named.extend(book.lowered.named.iter().cloned());
                }
                book.lowered = new;
            }
            if reader.vessel > book.vessel {
                book.vessel.clone_from(&reader.vessel);
            }
            for (k, h) in &reader.handed {
                book.handed.entry(k.clone()).or_insert_with(|| h.clone());
            }
            book.supplies.take(&reader.supplies.found);
            book.read.extend(file);
        })
    }
    /// The place of the move closest to a time, within a day of it.
    pub fn place_at(&self, at: i64) -> Option<String> {
        let book = self.book.lock().unwrap();
        let stations = book.moves.values().filter(|m| station(&m.place));
        let near = stations.min_by_key(|m| (m.at - at).abs())?;
        ((near.at - at).abs() < 86_400_000).then(|| near.place.clone())
    }
    /// The place the player is at, by id.
    fn here(&self) -> Option<String> {
        self.reader.lock().unwrap().here.clone()
    }
    /// The station the player is at, as the pages name it.
    pub fn docked_at(&self) -> Option<String> {
        let here = self.here().filter(|id| station(id))?;
        let book = self.book.lock().unwrap();
        book.places.get(&here).map(|raw| title(Some(raw)))
    }
    /// Whether the player is landed or lives at a place that can have a refinery.
    /// Those are the space stations and Levski, not cities, outposts or caves.
    pub fn refines(&self) -> bool {
        let here = {
            let reader = self.reader.lock().unwrap();
            reader.here.clone().filter(|_| reader.docked)
        };
        let Some(here) = here else { return false };
        // A place the log has not named yet could be one.
        self.book.lock().unwrap().places.get(&here).is_none_or(|raw| refinery(raw))
    }
    /// Ships of the player's that are no more, the oldest first.
    pub fn lost(&self, gone: Vec<Gone>) {
        *self.gone.lock().unwrap() = gone;
    }
    /// The last vehicle the log saw the player board, by the game's name for it.
    pub fn vessel(&self) -> Option<String> {
        self.book.lock().unwrap().vessel.as_ref().map(|v| v.1.clone())
    }
    /// What an item goes by. The scan knows names, and several classes can
    /// share one, so those are one item here.
    fn label(&self, item: &str) -> String {
        if item.starts_with('=') {
            return item.into();
        }
        let name = if self.names { names::exact(item) } else { Some(tidy(item)) };
        name.map_or_else(|| item.into(), |n| format!("={n}"))
    }
    /// What the pages call an item.
    fn naming(&self, class: &str) -> String {
        if let Some((name, size)) = boxful(class) {
            return format!("{name}, {} SCU box", if size == 125 { "1/8".into() } else { (size / 1000).to_string() });
        }
        let label = self.label(class);
        let name = label.strip_prefix('=').map(str::to_owned);
        name.or_else(|| self.names.then(|| names::readable(class)).flatten()).unwrap_or_else(|| tidy(class))
    }
    /// The seat the game reports carries a number of the ship it is in.
    pub fn sit(&self, seat: &str, now: i64) {
        let Some((class, id)) = seat.rsplit_once('_') else { return };
        let Ok(id) = id.parse() else { return };
        if let Some(v) = &mut self.reader.lock().unwrap().visit
            && v.left.is_none()
            && v.hull.is_none()
            && class.split('_').any(|w| w.len() > 2 && v.ship.split(' ').any(|s| s.eq_ignore_ascii_case(w)))
        {
            v.hull = Some((now, id));
        }
    }
    /// Gear in the storage of the ship the player just got into, in another one
    /// of its kind, or in the one just left out in space.
    pub fn reminder(&self, now: i64) -> Option<Value> {
        let visit = self.reader.lock().unwrap().visit.clone()?;
        let mut cards = self.book.lock().unwrap().aboard(|class| self.naming(class), &self.gone.lock().unwrap()).0;
        let hull = visit.hull.map(|h| h.1);
        let mine = |c: &Value| hull.is_some_and(|h| close(c["id"].as_str().unwrap_or_default(), h));
        let model = |c: &Value| c["name"].as_str().unwrap_or_default().split(' ').next().unwrap_or_default().to_owned();
        let card = |kind: &str, title: String, note: String, cards: &[&Value]| {
            json!({"id":format!("{}-{kind}", visit.at),"title":title,"text":listing(cards),"note":note})
        };
        if let Some((left, away)) = visit.left {
            let mine: Vec<_> = cards.iter().filter(|c| mine(c)).collect();
            let first = mine.first().filter(|_| away && now - left < REMIND)?;
            let title = format!("You left gear in the {}", model(first));
            return Some(card("left", title, "It is gone if that ship is destroyed, claimed or disappears.".into(), &mine));
        }
        if now - visit.hull.map_or(visit.at, |h| h.0) >= REMIND {
            return None;
        }
        // What was put in on this visit is not forgotten yet.
        for c in &mut cards {
            if let Some(items) = c["items"].as_array_mut() {
                items.retain(|i| i["at"].as_i64() < Some(visit.at));
            }
        }
        cards.retain(|c| c["items"].as_array().is_some_and(|i| !i.is_empty()));
        let (here, other): (Vec<_>, Vec<_>) = cards.iter().partition(|c| mine(c));
        if let Some(first) = here.first() {
            return Some(card("here", format!("You left gear in this {}", model(first)), "Take it before you leave the ship.".into(), &here));
        }
        let other: Vec<_> = other.into_iter().filter(|c| alike(&model(c), &visit.ship)).collect();
        let first = other.first()?;
        let near = first["near"].as_str().map(|n| format!(" It was last opened near {n}.")).unwrap_or_default();
        Some(if hull.is_some() {
            card("other", format!("You left gear in another {}", model(first)), format!("Not in this one.{near}"), &other)
        } else {
            card("maybe", format!("You left gear in a {}", model(first)), format!("It may be this one.{near}"), &other)
        })
    }
    fn live(&self, log: &Path) {
        let mut reader = self.reader.lock().unwrap();
        // The game holds the file at times. The next turn reads on.
        reader.known = self.known();
        let _ = reader.follow(log);
        let new = {
            let book = self.book.lock().unwrap();
            reader.supplies.found.new_build(&book.supplies).map(str::to_owned)
        };
        // As it was before anything on the new build counts.
        if let Some(build) = new
            && let Err(e) = self.keep(&format!("before-{build}"))
        {
            tracing::warn!("The inventory list was not copied before a new build: {e}");
        }
        let _ = self.add(&reader, None);
    }
    /// The numbers of all storage boxes found so far.
    fn known(&self) -> BTreeSet<String> {
        let book = self.book.lock().unwrap();
        let sized = book.boxes.iter().filter(|(_, b)| !b.size.is_empty());
        sized.map(|(id, _)| id.clone()).collect()
    }
    /// Read the logs of finished sessions, each one once.
    fn backups(&self, dir: &Path) {
        let Ok(files) = fs::read_dir(dir) else { return };
        let mut fresh: Vec<_> = {
            let book = self.book.lock().unwrap();
            files
                .flatten()
                .filter_map(|f| {
                    let name = f.file_name().to_string_lossy().into_owned();
                    let changed = f.metadata().and_then(|m| m.modified()).ok()?;
                    // The game may still be copying a file this young.
                    let settled = changed.elapsed().is_ok_and(|age| age.as_secs() > 30);
                    (name.ends_with(".log") && settled && !book.read.contains(&name))
                        .then(|| (changed, name, f.path()))
                })
                .collect()
        };
        // Oldest first, so the newest name of a place stays.
        fresh.sort();
        for (n, (_, name, path)) in fresh.iter().enumerate() {
            *self.left.lock().unwrap() = fresh.len() - n;
            let mut reader = Reader { known: self.known(), ..Default::default() };
            if reader.follow(path).is_ok() {
                let _ = self.add(&reader, Some(name.clone()));
            }
        }
        *self.left.lock().unwrap() = 0;
    }
    /// The boxes at each station, with what went on a ship or came off one since.
    pub fn ashore(&self, mut cases: Cases) -> Cases {
        let book = self.book.lock().unwrap();
        let patch = book.supplies.upgraded();
        let mut scans: BTreeMap<String, i64> = BTreeMap::new();
        for ((place, _), (_, at)) in &cases {
            let last = scans.entry(place.clone()).or_default();
            *last = (*last).max(*at);
        }
        // The scan did not see these there, or was before they came.
        for l in book.landed.iter().filter(|l| Some(l.at) > patch) {
            let at = scans.get(&l.place).copied().unwrap_or_default();
            if l.at > at {
                cases.entry((l.place.clone(), l.name.clone())).or_insert((0, at));
            }
        }
        let gone = book.loads.iter().map(|l| (l.at, &l.place, &l.name, -l.n));
        let mut all: Vec<_> = gone.chain(book.landed.iter().map(|l| (l.at, &l.place, &l.name, l.n))).collect();
        all.sort_by_key(|(at, ..)| *at);
        for (at, place, name, by) in all {
            if let Some((n, since)) = cases.get_mut(&(place.clone(), name.clone()))
                && at > *since
                && Some(at) > patch
            {
                *n = (i64::from(*n) + by).max(0) as u32;
            }
        }
        cases.retain(|_, (n, _)| *n > 0);
        cases
    }
    /// What the page needs to ask about cargo.
    fn dock(&self, cases: Cases, now: i64) -> Value {
        let at = self.here();
        let cases = self.ashore(cases);
        let book = self.book.lock().unwrap();
        let r = &book.raised;
        let open = r.at > book.answered && now - r.at < ASKED;
        // What the search at the elevator would have listed.
        let words = r.sought.to_lowercase();
        let found = |((place, name), _): &(&(String, String), &(u32, i64))| {
            open && !words.is_empty() && *place == r.place && name.to_lowercase().contains(&words)
        };
        let found: Vec<_> = cases.iter().filter(found).map(|((_, name), _)| name).take(6).collect();
        let raised = open.then(|| json!({"at":r.at,"place":r.place,"sought":r.sought,"found":found}));
        let l = &book.lowered;
        let aboard: BTreeSet<_> = book.cargo(&[]).iter().filter_map(|s| s["items"].as_array().cloned()).flatten()
            .filter_map(|i| i["name"].as_str().map(str::to_owned)).collect();
        let names = |classes: &BTreeSet<String>| -> BTreeSet<String> { classes.iter().map(|c| self.naming(c)).collect() };
        let named: BTreeSet<_> = names(&l.named).intersection(&aboard).cloned().collect();
        // A contract at the elevator took it.
        let taken = book.handed.values().any(|h| (0..SENT).contains(&(h.at - l.at)));
        // The game would have named all there is on the ships, and did not.
        let empty = named.is_empty() && aboard.is_subset(&names(&book.shown));
        let open = l.at > book.unloaded && (TAKEN..ASKED).contains(&(now - l.at)) && !aboard.is_empty() && !taken && !empty;
        let lowered = open.then(|| json!({"at":l.at,"place":l.place,"named":named}));
        let cases: Vec<_> = cases.iter().map(|((place, name), (n, _))| json!({"place":place,"name":name,"n":n})).collect();
        let places: BTreeMap<_, _> = book.places.iter().filter(|(id, _)| station(id)).map(|(id, raw)| (id, title(Some(raw)))).collect();
        json!({"raised":raised,"lowered":lowered,"here":r.place,"at":at,
            "ship":r.ship.as_ref().filter(|_| r.at > book.answered && now - r.at < ASKED).or(book.vessel.as_ref().map(|v| &v.1)),"cases":cases,"places":places})
    }
    /// Note cargo, take it off a ship again, or leave a question unanswered.
    fn load(&self, to: Loaded, now: i64) -> std::io::Result<bool> {
        let known = {
            let book = self.book.lock().unwrap();
            match &to {
                Loaded::Add { place, .. } => book.places.contains_key(place) && station(place),
                Loaded::Back(ship) => book.loads.iter().any(|l| l.ship == *ship),
                Loaded::Skip(at) => book.raised.at == *at,
                Loaded::Off { ship, name, n, place, .. } => {
                    let left = book.loads.iter().zip(book.still()).filter(|(l, _)| l.ship == *ship && l.name == *name);
                    book.places.contains_key(place) && station(place) && (1..=left.map(|(_, n)| n).sum()).contains(n)
                }
                Loaded::Kept(at) => book.lowered.at == *at,
            }
        };
        if known {
            self.edit(|book| match to {
                Loaded::Add { ship, name, n, place } => {
                    // It was loaded when it came up, not when it is written down.
                    // An answer that comes after a delivery still counts for it.
                    let asked = book.raised.at > book.answered && book.raised.place == place && now - book.raised.at < ASKED;
                    let at = if asked { book.raised.at } else { now };
                    book.loads.push(Load { at, ship, name, place, n, off: 0 });
                    book.loads.sort_by_key(|l| l.at);
                }
                Loaded::Back(ship) => {
                    let left = book.still();
                    for (l, left) in book.loads.iter_mut().zip(left).filter(|(l, _)| l.ship == ship) {
                        l.n -= left;
                    }
                    book.loads.retain(|l| l.n > 0);
                }
                Loaded::Skip(at) => book.answered = at,
                Loaded::Off { ship, name, n, place, at } => {
                    // It counts from when the elevator went down, so a scan made
                    // since then has it already.
                    let at = at.filter(|at| *at == book.lowered.at && place == book.lowered.place).unwrap_or(now);
                    let left = book.still();
                    let mut more = n;
                    for (l, left) in book.loads.iter_mut().zip(left).filter(|(l, _)| l.ship == ship && l.name == name) {
                        let off = more.min(left);
                        (l.off, more) = (l.off + off, more - off);
                    }
                    book.landed.push(Landed { at, name, place, n });
                }
                Loaded::Kept(at) => book.unloaded = at,
            })?;
        }
        Ok(known)
    }
    /// Every place's name by its number.
    pub fn stations(&self) -> Value {
        let book = self.book.lock().unwrap();
        book.places.iter().map(|(id, raw)| (id.clone(), title(Some(raw)).into())).collect::<serde_json::Map<_, _>>().into()
    }
    /// Materials the player entered for storage boxes, each box and stack on its own.
    pub fn inside(&self) -> Vec<Inside> {
        let book = self.book.lock().unwrap();
        let mut all = vec![];
        for (id, b) in &book.boxes {
            // A fabricator does not reach a box on a ship.
            let Some(place) = b.station.as_ref().filter(|_| b.ship().is_none()) else { continue };
            let doubt = book.doubt(id);
            all.extend(book.inside(id).map(|s| Inside {
                id: id.clone(),
                name: book.called(id),
                place: place.clone(),
                material: s.name.clone(),
                quality: s.quality,
                amount: s.amount,
                n: 0,
                at: s.at,
                doubt,
            }));
        }
        all
    }
    /// Boxes of materials moved by hand since they were scanned: takes them off
    /// `materials` at one place, adds them at the other, and gives what they
    /// put into storage boxes. The log names the material and the size. Quality
    /// and amount are those of the boxes of that size where it came from.
    /// Storage boxes on a ship are left out unless `all` are asked for.
    pub fn shift(&self, materials: &mut Vec<Material>, kinds: &[Kind], all_boxes: bool) -> Vec<Inside> {
        let book = self.book.lock().unwrap();
        let since = book.supplies.upgraded();
        let mut left: Vec<Kind> = kinds.to_vec();
        let scanned = |place: &str| kinds.iter().filter(|k| k.place == place).map(|k| k.at).min();
        let mut held: BTreeMap<String, Vec<(Kind, bool)>> = BTreeMap::new();
        // Boxes that were opened with the scan on.
        for k in &left {
            if let Some(id) = k.place.strip_prefix(BOX) {
                let one = Kind { n: 1, ..k.clone() };
                held.entry(id.into()).or_default().extend((0..k.n).map(|_| (one.clone(), true)));
            }
        }
        left.retain(|k| station(&k.place));
        materials.retain(|m| station(&m.place));
        // What went in or out before a box was seen empty, or read, is no matter.
        let past = |id: &str, at: i64| book.boxes.get(id).is_some_and(|b| Some(at) <= b.empty);
        // Both ends of one move have the same key, up to the last number.
        let mut moves: BTreeMap<(i64, &str), [Option<&Move>; 2]> = BTreeMap::new();
        for (key, m) in book.moves.iter().filter(|(_, m)| Some(m.at) > since && m.class.contains("_Commodity_")) {
            let both = moves.entry((m.at, key.rsplit_once('-').map_or(key, |k| k.0))).or_default();
            both[usize::from(m.n > 0)] = Some(m);
        }
        for ((at, _), [from, to]) in moves {
            let Some(m) = from.or(to) else { continue };
            let Some((name, size)) = boxful(&m.class) else { continue };
            let same = |k: &Kind| k.size == size && k.name.eq_ignore_ascii_case(&name);
            for _ in 0..m.n.abs().min(200) {
                let mut one: Option<(Kind, bool)> = None;
                if let Some(from) = from {
                    if let Some(id) = from.place.strip_prefix(BOX) {
                        if let Some(all) = held.get_mut(id).filter(|_| !past(id, at)) {
                            one = all.iter().rposition(|(k, _)| same(k)).map(|i| all.remove(i));
                        }
                    } else {
                        let like: Vec<usize> = (0..left.len()).filter(|i| left[*i].place == from.place && same(&left[*i]) && left[*i].n > 0).collect();
                        // The most common one, which is certain when it is the only.
                        if let Some(i) = like.iter().copied().max_by_key(|i| left[*i].n) {
                            one = Some((left[i].clone(), like.len() == 1));
                            // A scan after the move has it off already.
                            if left[i].at < at {
                                left[i].n -= 1;
                                tally(materials, &left[i], &from.place, -1);
                            }
                        }
                    }
                }
                let Some(to) = to else { continue };
                let Some((mut kind, sure)) = one else { continue };
                kind.at = at;
                if let Some(id) = to.place.strip_prefix(BOX) {
                    if past(id, at) {
                        continue;
                    }
                    held.entry(id.into()).or_default().push((kind, sure));
                } else if scanned(&to.place).is_some_and(|t| t < at) {
                    tally(materials, &kind, &to.place, 1);
                    kind.place.clone_from(&to.place);
                    kind.n = 1;
                    left.push(kind);
                }
            }
        }
        materials.retain(|m| m.boxes > 0 && m.amount > 0);
        let mut all = vec![];
        for (id, kinds) in held {
            let Some(b) = book.boxes.get(&id) else { continue };
            let near = b.station.clone().filter(|_| b.ship().is_none());
            let Some(place) = near.or_else(|| all_boxes.then(String::new)) else { continue };
            // What the player entered later is what is in it.
            let since = b.empty.max(book.inside(&id).map(|s| s.at).max());
            let mut sums: BTreeMap<(String, Option<u32>), Inside> = BTreeMap::new();
            for (k, sure) in kinds.into_iter().filter(|(k, _)| Some(k.at) > since) {
                let sum = sums.entry((k.name.clone(), k.quality)).or_insert_with(|| Inside {
                    id: id.clone(),
                    name: book.called(&id),
                    place: place.clone(),
                    material: k.name.clone(),
                    quality: k.quality,
                    amount: 0,
                    n: 0,
                    at: k.at,
                    doubt: b.doubt(since).is_some(),
                });
                sum.n += 1;
                sum.amount += u64::from(k.amount) * 1000;
                sum.at = sum.at.max(k.at);
                sum.doubt |= !sure;
            }
            all.extend(sums.into_values());
        }
        all
    }
    /// The player's name for a storage box, or what it is.
    pub fn named(&self, id: &str) -> String {
        self.book.lock().unwrap().called(id)
    }
    /// The storage boxes the player has open now.
    pub fn opened(&self) -> Vec<(String, String)> {
        self.reader.lock().unwrap().opened.clone().into_iter().collect()
    }
    /// The scan reads what is in a box since then, so nothing from before holds.
    pub fn looked(&self, id: &str, at: i64) {
        let _ = self.edit(|book| {
            let b = book.boxes.entry(id.into()).or_default();
            b.empty = b.empty.max(Some(at));
        });
    }
    /// Add a material to a box, or take the one entered at a time off again.
    /// False when there is no such box.
    fn fill(&self, id: &str, add: Option<Stack>, take: Option<i64>) -> std::io::Result<bool> {
        if self.book.lock().unwrap().boxes.get(id).is_none_or(|b| b.size.is_empty()) {
            return Ok(false);
        }
        self.edit(|book| {
            let all = book.inside.entry(id.into()).or_default();
            all.retain(|s| Some(s.at) != take);
            if let Some(mut new) = add {
                new.at = all.iter().map(|s| s.at + 1).max().map_or(new.at, |at| at.max(new.at));
                all.push(new);
            }
        })?;
        Ok(true)
    }
    /// The player's name for a storage box, or none, and when they say it is
    /// empty, which goes for a ship too. False when there is no such box.
    fn call(&self, id: &str, name: Option<&str>, empty: Option<i64>) -> std::io::Result<bool> {
        if let Some(ship) = id.strip_prefix(HOLD) {
            let known = empty.is_some() && self.book.lock().unwrap().loads.iter().any(|l| l.ship == ship);
            if known {
                self.edit(|book| {
                    let left = book.still();
                    let mine = book.loads.iter_mut().zip(left).filter(|(l, _)| l.ship == ship);
                    mine.for_each(|(l, left)| l.off += left);
                })?;
            }
            return Ok(known);
        }
        if empty.is_some() && self.book.lock().unwrap().ships.contains_key(id) {
            self.edit(|book| {
                if let Some(b) = book.ships.get_mut(id) {
                    b.empty = b.empty.max(empty);
                }
            })?;
            return Ok(true);
        }
        if self.book.lock().unwrap().boxes.get(id).is_none_or(|b| b.size.is_empty()) {
            return Ok(false);
        }
        self.edit(|book| {
            if let (Some(b), Some(at)) = (book.boxes.get_mut(id), empty) {
                b.empty = b.empty.max(Some(at));
            }
            match name {
                Some("") => drop(book.called.remove(id)),
                Some(name) => drop(book.called.insert(id.into(), name.into())),
                None => {}
            }
        })?;
        Ok(true)
    }
    /// The player's own count, or none to go back to the moves alone.
    /// False when neither a move nor the scan ever named it at that place.
    fn count(
        &self,
        place: &str,
        class: &str,
        n: Option<i64>,
        at: i64,
        found: &[Found],
    ) -> std::io::Result<bool> {
        let label = self.label(class);
        let known = {
            let book = self.book.lock().unwrap();
            book.moves
                .values()
                .any(|m| m.place == place && m.class == class)
                || found
                    .iter()
                    .any(|f| f.place == place && class.strip_prefix('=') == Some(&f.name))
        };
        if known {
            self.edit(|book| {
                book.counts.retain(|k, _| {
                    k.split_once('|')
                        .is_none_or(|(p, c)| p != place || self.label(c) != label)
                });
                if let Some(n) = n {
                    book.counts.insert(key(place, class), Count { n, at, patch: false, unread: 0 });
                }
            })?;
        }
        Ok(known)
    }
    /// All moves by place and item, and where each count starts from: the later
    /// of the scan and the player's own.
    fn gather<'a>(
        &self,
        book: &'a Book,
        found: &[Found],
    ) -> (BTreeMap<String, Vec<&'a Move>>, BTreeMap<String, Start>) {
        let mut rows: BTreeMap<String, Vec<&Move>> = BTreeMap::new();
        // Boxes of materials in a storage box are in `shift`, with what they hold.
        let own = |m: &&Move| station(&m.place) || (m.place.starts_with(BOX) && boxful(&m.class).is_none());
        for m in book.moves.values().filter(own) {
            rows.entry(key(&m.place, &self.label(&m.class))).or_default().push(m);
        }
        let mut starts: BTreeMap<String, Start> = BTreeMap::new();
        for f in found {
            let id = key(&f.place, &format!("={}", f.name));
            rows.entry(id.clone()).or_default();
            starts.insert(id, Start { n: f.n, at: f.at, unread: f.unread, from: "scan" });
        }
        for (k, c) in &book.counts {
            let Some((place, item)) = k.split_once('|') else { continue };
            let id = key(place, &self.label(item));
            if starts.get(&id).is_none_or(|s| s.at < c.at) {
                rows.entry(id.clone()).or_default();
                let from = if c.patch { "patch" } else { "you" };
                starts.insert(id, Start { n: c.n, at: c.at, unread: c.unread, from });
            }
        }
        // A major patch delivers everything to one station, so the others start
        // empty. The one that got it all has to be known by a count.
        if let Some(at) = book.supplies.upgraded() {
            let counted: BTreeSet<_> = starts
                .iter()
                .filter(|(_, s)| s.at >= at)
                .filter_map(|(id, _)| id.split_once('|').map(|(p, _)| p.to_owned()))
                .filter(|p| station(p))
                .collect();
            for (id, moves) in &rows {
                let place = id.split_once('|').map_or("", |(p, _)| p);
                if !counted.is_empty() && station(place) && !counted.contains(place) && moves.iter().any(|m| m.at > at) {
                    starts.entry(id.clone()).or_insert(Start { n: 0, at, unread: 0, from: "start" });
                }
            }
        }
        // The game listed the box empty, so everything in it starts from there.
        for id in rows.keys() {
            let place = id.split_once('|').and_then(|(p, _)| p.strip_prefix(BOX));
            if let Some(at) = place.and_then(|p| book.boxes.get(p)?.empty)
                && starts.get(id).is_none_or(|s| s.at < at)
            {
                starts.insert(id.clone(), Start { n: 0, at, unread: 0, from: "empty" });
            }
        }
        (rows, starts)
    }
    /// A patch delivers what was in every station to one, and wipes ammo and
    /// supplies. The log tells neither, so the player is asked.
    fn patch(&self, book: &Book, found: &[Found]) -> Option<Patch> {
        let new = book.supplies.patched().filter(|p| p.at > book.settled)?;
        let (version, at) = (if new.major { new.version } else { new.build }, new.at);
        let (rows, starts) = self.gather(book, found);
        let wiped = if self.names { names::of(supplies::wiped) } else { Default::default() };
        let mut patch = Patch { version: version.into(), major: new.major, at, items: BTreeMap::new(), old: vec![] };
        for (id, start) in starts.iter().filter(|(_, s)| s.at < at) {
            let (place, item) = id.split_once('|')?;
            // Whether a patch leaves a storage box alone is not known.
            if place.starts_with(BOX) {
                continue;
            }
            let moves = &rows[id];
            let since: i64 = moves.iter().filter(|m| m.at > start.at && m.at < at).map(|m| m.n).sum();
            let gone = item.strip_prefix('=').is_some_and(|n| wiped.contains(n))
                || moves.iter().any(|m| supplies::wiped(&m.class));
            let sum = patch.items.entry(item.into()).or_insert((0, 0, gone));
            sum.0 += (start.n + since).max(0);
            sum.1 += start.unread;
            patch.old.push((place.into(), item.into()));
        }
        patch.items.values().any(|i| i.0 > 0).then_some(patch)
    }
    /// Copy the lists as they are now, next to themselves.
    fn keep(&self, why: &str) -> std::io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let dir = Path::new(path).parent().unwrap_or(Path::new("."));
        for name in ["inventory-live", "inventory-scan"] {
            let from = dir.join(format!("{name}.json"));
            if from.exists() {
                fs::copy(&from, dir.join(format!("{name}-{why}.json")))?;
            }
        }
        Ok(())
    }
    /// The player's answer: the station it all went to, or none when nothing
    /// moved, and whether ammo and supplies are gone. False when there is no
    /// patch to answer for.
    fn settle(&self, to: Option<&str>, wipe: bool, found: &[Found]) -> std::io::Result<bool> {
        let (patch, later) = {
            let book = self.book.lock().unwrap();
            let Some(patch) = self.patch(&book, found) else { return Ok(false) };
            if to.is_some_and(|to| !book.places.contains_key(to)) {
                return Ok(false);
            }
            let (_, starts) = self.gather(&book, found);
            // Counted there since the patch, so that is the better number.
            let later: BTreeSet<_> =
                starts.into_iter().filter(|(_, s)| s.at >= patch.at).map(|(id, _)| id).collect();
            (patch, later)
        };
        if to.is_some() || wipe {
            self.keep(&format!("before-answer-{}", patch.version))?;
        }
        self.edit(|book| {
            book.settled = patch.at;
            let count = |n, unread| Count { n, at: patch.at, patch: true, unread };
            let Some(to) = to else {
                for (place, item) in patch.old {
                    if wipe && patch.items[&item].2 {
                        book.counts.insert(key(&place, &item), count(0, 0));
                    }
                }
                return;
            };
            for (place, item) in patch.old {
                book.counts.insert(key(&place, &item), count(0, 0));
            }
            for (item, (n, unread, gone)) in patch.items {
                let id = key(to, &item);
                if !later.contains(&id) {
                    book.counts.insert(id, if gone && wipe { count(0, 0) } else { count(n, unread) });
                }
            }
        })?;
        Ok(true)
    }
    /// `found` is what the scan read. Later moves change what a count starts from.
    pub fn view(&self, found: &[Found]) -> Value {
        let left = *self.left.lock().unwrap();
        // Not worth a wait while a log is read.
        let here = self.reader.try_lock().and_then(|r| r.here.clone());
        let book = self.book.lock().unwrap();
        let (mut rows, starts) = self.gather(&book, found);
        // What a patch took away is not worth a line until something moves.
        rows.retain(|id, moves| {
            starts.get(id).is_none_or(|s| {
                !matches!(s.from, "patch" | "empty") || s.n > 0 || s.unread > 0 || moves.iter().any(|m| m.at > s.at)
            })
        });
        // Old logs still being read could hold a later session.
        let patch = (left == 0).then(|| self.patch(&book, found)).flatten().map(|p| {
            let first = book.moves.values().filter(|m| m.at >= p.at && station(&m.place)).min_by_key(|m| m.at);
            let places: BTreeMap<_, _> =
                book.places.iter().map(|(id, raw)| (id, title(Some(raw)))).collect();
            json!({"version":p.version,"major":p.major,"at":p.at,"places":places,
                "suggest":first.map(|m| m.place.clone()).or(here),
                "kept":p.items.values().filter(|i| i.0 > 0 && !i.2).count(),
                "gone":p.items.values().filter(|i| i.0 > 0 && i.2).count()})
        });
        // An item is under the same filter at every station.
        let sections: BTreeMap<&str, &str> =
            found.iter().map(|f| (f.name.as_str(), f.section.as_str())).collect();
        let mut items: Vec<(i64, Value)> = rows
            .iter()
            .map(|(id, moves)| {
                let mut moves = moves.clone();
                moves.sort_by_key(|m| m.at);
                let last = moves.last();
                let (place, label) = id.split_once('|').unwrap_or_default();
                let class = last.map_or(label, |m| &m.class);
                let start = starts.get(id);
                let sum = |sign: i64| -> i64 {
                    moves.iter().map(|m| (m.n * sign).max(0)).sum()
                };
                let count = start.map(|c| {
                    let since: i64 = moves.iter().filter(|m| m.at > c.at).map(|m| m.n).sum();
                    // Below zero means the start was wrong, not that some are owed.
                    json!({"now":(c.n + since).max(0),"short":c.n + since < 0,"set":c.n,"at":c.at,"unread":c.unread,"from":c.from})
                });
                let name = label.strip_prefix('=').map(str::to_owned);
                let name = name.or_else(|| self.names.then(|| names::readable(class)).flatten());
                let at = last.map_or(0, |m| m.at).max(start.map_or(0, |s| s.at));
                let recent: Vec<_> = moves
                    .iter()
                    .rev()
                    .take(RECENT)
                    .map(|m| json!({"at":m.at,"n":m.n,"how":m.how}))
                    .collect();
                let name = name.unwrap_or_else(|| self.naming(class));
                (
                    at,
                    json!({"item":class,"place":place,
                        "section":sections.get(name.as_str()),"name":name,
                        "in":sum(1),"out":sum(-1),"moves":recent,"count":count}),
                )
            })
            .collect();
        items.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let used: BTreeSet<&str> = rows.keys().filter_map(|k| k.split_once('|')).map(|k| k.0).collect();
        let places: BTreeMap<&str, String> = used
            .into_iter()
            .map(|id| {
                let name = id.strip_prefix(BOX).map(|id| book.called(id));
                (id, name.unwrap_or_else(|| title(book.places.get(id).map(String::as_str))))
            })
            .collect();
        let name = |class: &str| self.naming(class);
        let mut boxes: Vec<_> = book.boxes.iter().filter(|(_, b)| !b.size.is_empty()).collect();
        boxes.sort_by_key(|(_, b)| std::cmp::Reverse(b.last()));
        let boxes: Vec<_> = boxes
            .into_iter()
            .map(|(id, b)| {
                let place = format!("{BOX}{id}");
                let mut moves: Vec<_> = book.moves.values().filter(|m| m.place == place).collect();
                moves.sort_by_key(|m| std::cmp::Reverse(m.at));
                let moves: Vec<_> = moves
                    .into_iter()
                    .take(RECENT)
                    .map(|m| json!({"at":m.at,"n":m.n,"how":m.how,"name":name(&m.class)}))
                    .collect();
                let doubt = b.doubt(b.empty);
                let inside: Vec<_> = book
                    .inside(id)
                    .map(|s| json!({"name":s.name,"quality":s.quality,"amount":s.amount as f64 / 1e6,"at":s.at}))
                    .collect();
                json!({"materials":inside,"changed":book.doubt(id),
                    "just":b.last().is_some_and(|at| earnings::now() - at < JUST),
                    // Only when it was not empty, and with nothing moved since.
                    "used":b.used.filter(|u| u.1 > 0 && Some(u.0) > b.empty.max(doubt)
                        && moves.first().is_none_or(|m| m["at"].as_i64() < Some(u.0)))
                        .map(|(at, n)| json!({"at":at,"n":n as f64 / 1e6})),
                    "aboard":b.ship().map(|(at, ship)| json!({"at":at,"ship":ship})),
                    "put":b.put.iter().filter(|(at, _)| Some(**at) > b.empty).map(|(_, n)| n).sum::<u32>(),
                    "loaded":b.loaded.filter(|at| Some(*at) > b.empty),
                    "id":id,"place":place,"name":book.called(id),"size":b.size,"moves":moves,"seen":b.last(),
                    "named":book.called.contains_key(id),
                    "opened":b.opened.map(|(at, n)| json!({"at":at,"n":n})),
                    "station":b.station.as_ref().map(|s| title(book.places.get(s).map(String::as_str))),
                    // Only since it was last seen empty, as before that is no matter.
                    "carried":b.carried.filter(|at| b.empty.is_none_or(|e| *at > e)),"empty":b.empty})
            })
            .collect();
        let gone = self.gone.lock().unwrap().clone();
        let mut ships = book.cargo(&gone);
        let (there, lost) = book.aboard(name, &gone);
        ships.extend(there);
        json!({
            "items":items.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
            "places":places,"boxes":boxes,"ships":ships,"gone":lost,"left":left,"patch":patch,
            "supplies":book.supplies.view(|class| {
                self.names.then(|| names::readable(class)).flatten().unwrap_or_else(|| tidy(class))
            }),
            "since":book.moves.values().map(|m| m.at).min(),
        })
    }
}
/// What is there now, by item and place, where a count is known.
pub fn owned(view: &Value) -> Vec<Value> {
    let rows = view["items"].as_array().map_or(&[][..], Vec::as_slice);
    rows.iter()
        .filter(|r| r["count"]["now"].as_i64().is_some_and(|n| n > 0))
        .map(|r| {
            let place = r["place"].as_str().and_then(|p| view["places"].get(p));
            json!({"name":r["name"],"n":r["count"]["now"],"place":place,"unread":r["count"]["unread"],
                "at":r["count"]["at"],"section":r["section"]})
        })
        .collect()
}
/// A class the name file does not know, as words.
fn tidy(class: &str) -> String {
    let mut words = String::new();
    let mut before = ' ';
    for c in class.chars() {
        // "SunsetBerry" is two words, "KLWE" is one.
        if c.is_uppercase() && before.is_lowercase() {
            words.push(' ');
        }
        words.push(if matches!(c, '_' | '-') { ' ' } else { c });
        before = c;
    }
    // How the files sort these says nothing to a player.
    let mut words = words.split_whitespace().collect::<Vec<_>>();
    if matches!(words.first(), Some(&"Harvestable" | &"Carryable" | &"FPS")) {
        words.retain(|w| {
            !matches!(*w, "Harvestable" | "Carryable" | "FPS" | "Consumable" | "Trophy" | "Mineral" | "1H" | "2H")
        });
    }
    let words = words.join(" ");
    let mut c = words.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}
/// The game's name of a place as a player knows it.
pub(crate) fn title(raw: Option<&str>) -> String {
    let Some(raw) = raw else {
        return "Unnamed place".into();
    };
    // "location_ht_a_habitation_xl_hub_001 (Devera's Square)".
    if let Some((_, name)) = raw.strip_suffix(')').filter(|r| r.starts_with("location_")).and_then(|r| r.split_once(" (")) {
        return name.into();
    }
    let known = match raw {
        "RR_ARC_LEO" => "Baijini Point",
        "RR_CRU_LEO" => "Seraphim Station",
        "RR_HUR_LEO" => "Everus Harbor",
        "RR_MIC_LEO" => "Port Tressler",
        "RR_P3_LEO" => "Orbituary",
        "RR_P6_LEO" => "Ruin Station",
        "RR_P2_L4" => "Checkmate",
        "RR_P3_L1" => "Starlight Service Station",
        "RR_P5_L2" => "Gaslight",
        "RR_P5_L4" => "Rod's Fuel 'N Supplies",
        "Nyx_Levski" => "Levski",
        "Stanton3_Area18" => "Area18",
        "Stanton4_NewBabbage" => "New Babbage",
        "TheCollectorAsteroid_Stanton4" => "Wikelo Emporium Kinga Station",
        "TheCollectorAsteroid_Stanton1" => "Wikelo Emporium Dasi Station",
        "TheCollectorAsteroid_Stanton2" => "Wikelo Emporium Selo Station",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    // "RR_CRU_L1" is "CRU-L1" on the star map.
    if let Some((body, point)) = raw.strip_prefix("RR_").and_then(|r| r.split_once('_'))
        && point.starts_with('L')
        && point.len() == 2
    {
        return format!("{body}-{point}");
    }
    if let Some(gate) = raw.strip_prefix("RR_JP_") {
        let mut text = String::new();
        for c in gate.chars() {
            if c.is_uppercase() && !text.is_empty() {
                text += " to ";
            }
            text.push(c);
        }
        return text + " gateway";
    }
    // Drop the planet in "Stanton1_Lorville".
    let short = match raw.split_once('_') {
        Some((head, rest)) if head.starts_with("Stanton") || head.starts_with("Pyro") => rest,
        _ => raw,
    };
    tidy(short)
}

#[derive(Deserialize)]
pub struct Ask {
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
}
fn answer(app: &App, control: bool, seen: Option<&str>) -> Response {
    let mut view = app.inventory.view(&app.scan.found());
    let held = app.inventory.shift(&mut vec![], &app.scan.kinds(), true);
    for b in view["boxes"].as_array_mut().into_iter().flatten() {
        let own = held.iter().filter(|h| b["id"] == h.id.as_str());
        b["held"] = own.map(|h| json!({"name":h.material,"quality":h.quality.filter(|q| *q > 0),"amount":h.amount as f64 / 1e6,"n":h.n,"at":h.at,"doubt":h.doubt})).collect();
    }
    view["control"] = control.into();
    view["dock"] = app.inventory.dock(app.scan.cases(), earnings::now());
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
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Said {
    place: String,
    item: String,
    count: Option<i64>,
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(said): Json<Said>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if said.count.is_some_and(|n| !(0..=MOST).contains(&n)) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let known = app
        .inventory
        .count(&said.place, &said.item, said.count, earnings::now(), &app.scan.found())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !known {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(answer(&app, true, None))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivered {
    /// Where the patch put everything. None when nothing moved.
    place: Option<String>,
    /// Ammo, food and medical supplies are gone.
    wipe: bool,
}
pub async fn patch(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(to): Json<Delivered>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    match app.inventory.settle(to.place.as_deref(), to.wipe, &app.scan.found()) {
        Ok(true) => {
            // The qualities entered by hand go along. The answer is saved by
            // now and cannot be given twice, so a failure here is only noted.
            if let Some(name) = to.place.and_then(|p| app.inventory.stations()[p].as_str().map(str::to_owned)) {
                if let Err(why) = app.bench.deliver(&name, earnings::now()) {
                    tracing::warn!("Qualities entered by hand did not move to {name}: {why}");
                }
            }
            Ok(answer(&app, true, None))
        }
        Ok(false) => Err(StatusCode::CONFLICT),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Called {
    id: String,
    name: Option<String>,
    /// The player looked, and nothing is in it.
    #[serde(default)]
    empty: bool,
    add: Option<Added>,
    /// The time of a material to take off again.
    remove: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Added {
    name: String,
    quality: Option<u32>,
    /// SCU.
    amount: f64,
}
/// The game's own spelling of a material, or none when it has no such name.
fn material(name: &str, app: &App) -> Option<String> {
    let name = name.trim();
    let same = |n: &String| n.eq_ignore_ascii_case(name);
    let seen = app.scan.materials().into_iter().map(|m| m.name).find(same);
    seen.or_else(|| names::titles().into_iter().find(same))
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Loaded {
    Add { ship: String, name: String, n: i64, place: String },
    /// Everything still on this ship went back to where it came from.
    Back(String),
    /// Nothing more to write down for the freight elevator used at this time.
    Skip(i64),
    /// Went from a ship into a station, with the elevator that went down then.
    Off { ship: String, name: String, n: i64, place: String, at: Option<i64> },
    /// The same as `Skip` for an elevator that went down.
    Kept(i64),
}
pub async fn load(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(mut to): Json<Loaded>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Loaded::Add { ship, name, n, .. } = &mut to {
        *ship = ship.trim().into();
        if ship.is_empty() || ship.chars().count() > 64 || ship.chars().any(char::is_control) || !(1..=9999).contains(n) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let same = |n: &String| n.eq_ignore_ascii_case(name.trim()) || names::untagged(n).eq_ignore_ascii_case(name.trim());
        // Those are counted by the SCU, and this counts pieces.
        if app.scan.materials().iter().any(|m| same(&m.name)) {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        let case = app.scan.cases().into_keys().map(|(_, name)| name).find(same);
        let known = case.or_else(|| names::titles().iter().find(|n| same(n)).map(|n| names::untagged(n)));
        *name = known.ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    }
    match app.inventory.load(to, earnings::now()) {
        Ok(true) => Ok(answer(&app, true, None)),
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}
pub async fn call(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(to): Json<Called>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let name = to.name.as_deref().map(str::trim);
    if name.is_some_and(|n| n.chars().count() > 40 || n.chars().any(char::is_control)) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let add = match to.add {
        None => None,
        Some(a) => {
            let amount = (a.amount * 1e6).round();
            if !(1. ..=1e9).contains(&amount) || a.quality.is_some_and(|q| q > 1000) {
                return Err(StatusCode::BAD_REQUEST);
            }
            let name = material(&a.name, &app).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
            Some(Stack { name, quality: a.quality, amount: amount as u64, at: earnings::now() })
        }
    };
    if add.is_some() || to.remove.is_some() {
        return match app.inventory.fill(&to.id, add, to.remove) {
            Ok(true) => Ok(answer(&app, true, None)),
            Ok(false) => Err(StatusCode::NOT_FOUND),
            Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
        };
    }
    match app.inventory.call(&to.id, name, to.empty.then(earnings::now)) {
        Ok(true) => Ok(answer(&app, true, None)),
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    tokio::spawn(async move {
        for turn in 0u32.. {
            tokio::time::sleep(Duration::from_secs(3)).await;
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let log = &game::log();
                state.inventory.live(log);
                let now = earnings::now();
                state.inventory.sit(&state.feed.chair.lock().unwrap().clone(), now);
                state.feed.incidents.remind(state.inventory.reminder(now));
                for (id, at) in state.scan.opened(state.inventory.opened()) {
                    state.inventory.looked(&id, at);
                }
                state.scan.arrive(state.inventory.here());
                if turn.is_multiple_of(20) {
                    state.inventory.backups(&log.with_file_name("logbackups"));
                }
            })
            .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row<'a>(view: &'a Value, place: &str, item: &str) -> &'a Value {
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["place"] == place && r["item"] == item)
            .unwrap_or(&Value::Null)
    }
    #[test]
    fn stations_and_levski_can_refine() {
        for raw in ["RR_ARC_L1", "RR_P2_L4", "RR_JP_NyxCastra", "Nyx_Levski"] {
            assert!(refinery(raw), "{raw}");
        }
        for raw in ["Stanton1_Lorville", "Stanton2c_DrugLab_Jumptown", "Nyx_TSG_QVExtractionStation_026", "GrimHEX"] {
            assert!(!refinery(raw), "{raw}");
        }
    }
    #[test]
    fn moves_from_the_log() {
        let stock = Stock::open(true);
        let view = stock.view(&[]);
        let pens = row(&view, "501", "Demo_Medpen_01");
        assert_eq!((&pens["in"], &pens["out"]), (&json!(5), &json!(2)));
        assert_eq!(pens["name"], "Demo Medpen 01");
        // Put in by hand, then put on.
        let helmet = row(&view, "501", "Demo_Helmet_Red");
        assert_eq!((&helmet["in"], &helmet["out"]), (&json!(1), &json!(1)));
        // Bought here, so it is taken to be here.
        assert_eq!(row(&view, "501", "Demo_Rifle_Mag")["moves"][0]["how"], "bought");
        // One request failed and the other was never answered.
        assert!(row(&view, "501", "Demo_Rifle_01").is_null());
        assert!(row(&view, "502", "Demo_Rifle_01").is_null());
        // Three put in, then one dropped from the inventory screen.
        let pens = row(&view, "502", "Demo_Medpen_01");
        assert_eq!((&pens["in"], &pens["out"]), (&json!(3), &json!(1)));
        let drink = &view["supplies"]["items"][1];
        assert_eq!((&drink["name"], &drink["all"]["used"]), (&json!("Drink bottle demo"), &json!(1)));
        assert_eq!(view["places"]["501"], "Levski");
        assert_eq!(view["places"]["502"], "Nyx to Castra gateway");
        assert_eq!(view["items"].as_array().unwrap().len(), 4);
        assert_eq!(view["boxes"][0]["opened"]["n"], 0);
        // The game logs the player's name and id with each request.
        assert!(!view.to_string().contains("Pilot"));
    }
    #[test]
    fn storage_boxes_fill_and_empty() {
        let list = |at: &str, n: u32, search: &str| format!(
            "<2026-12-22T{at}.000Z> [Notice] <InventoryManagement> Freight Inventory Grid Requesting Inventory[900000000042:Container:0] for Player[Pilot]: Search Text:[{search}]. \n\
             <2026-12-22T{at}.100Z> [Notice] <InventoryManagement> Freight Inventory Grid InventoryDataRequest Successful Inventory[900000000042:Container:0] Elapsed[0.09]. Page info: HasPreviousPage[0], HasNextPage[0], StartCursor[MA==], EndCursor[MA==]. \n\
             <2026-12-22T{at}.200Z> [Notice] <InventoryManagement> Freight Inventory Grid InventoryDataRequest Successful for Player[Pilot] Inventory[900000000042:Container:0] Inventory Result Item Count:[{n}]. \n");
        let shift = |at: &str, id: u32, from: &str, to: &str, n: u32| format!(
            "<2026-12-22T{at}.200Z> [Notice] <Inventory Mgmt Request Queued> Queued Request[{id}] Type[Move] for 'Pilot' [1] Source Inventory[{from}] Target Inventory[{to}]. Source[Demo_Medpen_01] amount[{n}] rank[a]. Target[NULL] amount[0] rank[b]. Item[NONE] action[None]. \n\
             <2026-12-22T{at}.700Z> [Notice] <Player Inventory Request Complete> Request[{id}] for 'Pilot' [1] Type[Move] Result[Succeed] Item[0] CanLockQueue[Yes]. \n");
        let (inside, bag, station) = ("900000000042:Container:0", "77:Container:0", "1:Location:501");
        let token = "<2026-12-22T10:00:00.000Z> [Notice] <Inventory Token Flow> Requesting access token for User[Pilot, 1] on Inventory[Carryable_TBO_InventoryContainer_8SCU_900000000042, 900000000042] \n";
        let mut reader = Reader::default();
        let mut read = |stock: &Stock, rows: String| {
            rows.lines().for_each(|r| reader.observe(r));
            stock.add(&reader, None).unwrap();
            stock.view(&[])
        };
        let stock = Stock::open(true);
        let before = stock.view(&[])["items"].as_array().unwrap().len();
        // What kind of box it is can come after its first list.
        assert_eq!(read(&stock, list("09:59:00", 3, ""))["boxes"].as_array().unwrap().len(), 1);
        // Before its first empty list, only moves are known.
        let view = read(&stock, token.to_owned() + &shift("10:01:00", 30, bag, inside, 9));
        let pens = |view: &Value| row(view, "box-900000000042", "Demo_Medpen_01").clone();
        assert_eq!((&pens(&view)["in"], &pens(&view)["count"]), (&json!(9), &Value::Null));
        // A bag is no storage box.
        assert_eq!(view["items"].as_array().unwrap().len(), before + 1);
        // A search that finds nothing is not an empty box.
        let view = read(&stock, list("10:02:00", 0, "gun"));
        assert!(view["boxes"][0]["opened"]["n"] == 3 && !pens(&view).is_null());
        let view = read(&stock, list("10:03:00", 0, ""));
        assert!(pens(&view).is_null());
        assert_eq!((&view["boxes"][0]["name"], &view["boxes"][0]["opened"]["n"]), (&json!("Stor-All 8 SCU …0042"), &json!(0)));
        // From the station into the box, and part of it out again.
        let was = row(&view, "501", "Demo_Medpen_01")["out"].as_i64().unwrap();
        let view = read(&stock, shift("10:04:00", 31, station, inside, 6) + &shift("10:05:00", 32, inside, bag, 2));
        assert_eq!((&pens(&view)["count"]["now"], &pens(&view)["count"]["from"]), (&json!(4), &json!("empty")));
        assert_eq!(row(&view, "501", "Demo_Medpen_01")["out"], was + 6);
        assert!(view["boxes"][0]["carried"].is_null());
        // The freight elevator takes something, and the log does not say what.
        let taken = "<2026-12-22T10:06:00.000Z> [Notice] <CEntityComponentFreightElevatorUIProvider::RmTokenMoveItemStackResult> [FreightElevatorKioskUIProvider] Kiosk[5] - MoveItemStack Success - Moved from: 900000000042:Container:0 - Updating bindings ";
        assert!(!read(&stock, taken.into())["boxes"][0]["carried"].is_null());
        // Nor does it say where a stack from the station went, right after.
        let lifted = "<2026-12-22T10:07:00.000Z> [Notice] <CEntityComponentFreightElevatorUIProvider::RmTokenMoveItemStackResult> [FreightElevatorKioskUIProvider] Kiosk[5] - MoveItemStack Success - Moved from: 1:Location:501 - Updating bindings ";
        let view = read(&stock, format!("{lifted}\n{lifted}"));
        assert!(!view["boxes"][0]["loaded"].is_null());
        assert_eq!(view["boxes"][0]["put"], 2);
        assert_eq!(title(Some("location_ht_a_hub_001 (Devera's Square)")), "Devera's Square");
        assert!(stock.call("900000000042", Some("Torite"), None).unwrap());
        assert!(!stock.call("1", Some("Torite"), None).unwrap());
        let view = stock.view(&[]);
        assert_eq!((&view["boxes"][0]["name"], &view["places"]["box-900000000042"]), (&json!("Torite"), &json!("Torite")));
        assert!(!view.to_string().contains("Pilot"));
        // Read again from a finished log, nothing changes.
        assert_eq!(read(&stock, String::new()), view);
        // The player looked, and it is empty after all.
        let at = earnings::stamp("2026-12-22T11:00:00.000Z").unwrap();
        assert!(stock.call("900000000042", None, Some(at)).unwrap());
        let view = read(&stock, String::new());
        assert!(pens(&view).is_null() && view["boxes"][0]["carried"].is_null());
        assert_eq!(view["boxes"][0]["name"], "Torite");
    }
    #[test]
    fn a_box_opened_at_the_storage_screen() {
        let line = |s: &str, tag: &str, rest: &str| format!("<2026-12-24T15:03:{s}Z> [Notice] <{tag}> {rest} \n");
        let (station, inside, bag) = ("1:Location:501", "900000000042:Container:0", "77:Container:0");
        let open = |class: &str, id: &str| {
            line("01.000", "Inventory Mgmt Request Queued", &format!("Queued Request[28] Type[OpenNestedInventory] for 'Pilot' [1] Source Inventory[{station}] Target Inventory[INVALID]. Source[{class}] amount[0] rank[a]. Target[NULL] amount[0] rank[]. Item[NONE] action[None]."))
                + &line("01.050", "Query Inventory", "Elapsed[0.046361] for IInventoryAPI::AsyncQueryInventory.")
                + &line("01.060", "Query Inventory", &format!("Request[39] Inventory[{id}]"))
                + &line("01.100", "Player Inventory Request Complete", "Request[28] for 'Pilot' [1] Type[OpenNestedInventory] Result[Succeed] Item[0] CanLockQueue[Yes].")
        };
        let over = |s: &str, from: &str, to: &str, used: u32| line(s, "OnDragInventoryItemModifyTarget", &format!(
            "Source[{from}] Capacity[10000000000] UsedCapacity[2000.000000] MovedCapacity[2000.000000] CapacityAfter[0.000000] CapacityAfterPerc[0.2] | Target[{to}] Capacity[8000000] UsedCapacity[{used}.000000] MovedCapacity[0.000000] CapacityAfter[2000.000000]"));
        let shift = |s: &str, from: &str, to: &str, n: u32| {
            line(&format!("{s}.200"), "Inventory Mgmt Request Queued", &format!("Queued Request[{s}] Type[Move] for 'Pilot' [1] Source Inventory[{from}] Target Inventory[{to}]. Source[Demo_Medpen_01] amount[{n}] rank[a]. Target[NULL] amount[0] rank[b]. Item[NONE] action[None]."))
                + &line(&format!("{s}.700"), "Player Inventory Request Complete", &format!("Request[{s}] for 'Pilot' [1] Type[Move] Result[Succeed] Item[0] CanLockQueue[Yes]."))
        };
        let read = |stock: &Stock, rows: String| {
            let mut reader = Reader { known: stock.known(), ..Default::default() };
            rows.lines().for_each(|r| reader.observe(r));
            stock.add(&reader, None).unwrap();
            let view = stock.view(&[]);
            view["boxes"].as_array().unwrap().iter().find(|b| b["id"] == "900000000042").cloned().map(|b| (b, view))
        };
        let stock = Stock::open(true);
        // A bag opened the same way is no storage box.
        assert!(read(&stock, open("rsi_light_backpack_01", inside)).is_none());
        let (b, _) = read(&stock, open("Carryable_TBO_InventoryContainer_8SCU", inside)).unwrap();
        assert_eq!((&b["size"], b["seen"].is_null(), b["empty"].is_null()), (&json!("8 SCU"), false, true));
        // The next session does not say again what the number is.
        let (b, view) = read(&stock, over("02.900", station, inside, 0) + &shift("03", station, inside, 5) + &shift("06", inside, bag, 2)).unwrap();
        let pens = row(&view, "box-900000000042", "Demo_Medpen_01");
        assert_eq!((&pens["count"]["now"], &pens["count"]["from"]), (&json!(3), &json!("empty")));
        assert_eq!((&b["moves"][0]["n"], &b["moves"][1]["n"], &b["moves"][0]["name"]), (&json!(-2), &json!(5), &json!("Demo Medpen 01")));
        // A stack the player says is in it, until it is seen empty again.
        let stack = |at| Stack { name: "Demo Agricium".into(), quality: Some(500), amount: 250_000, at };
        let at = |s: &str| earnings::stamp(&format!("2026-12-24T15:03:{s}Z")).unwrap();
        assert!(stock.fill("900000000042", Some(stack(at("07.000"))), None).unwrap());
        assert!(stock.fill("900000000042", Some(stack(at("07.000"))), None).unwrap());
        assert!(!stock.fill("1", Some(stack(1)), None).unwrap());
        let held = stock.inside();
        assert_eq!((held.len(), &held[0].place[..], held[0].amount, held[0].doubt), (2, "501", 250_000, false));
        assert!(stock.fill("900000000042", None, Some(at("07.001"))).unwrap());
        assert_eq!(stock.inside().len(), 1);
        // Held over a box with something in it, or lifted inside its own.
        let was = b["empty"].clone();
        let (b, _) = read(&stock, over("08.000", station, inside, 2000) + &over("08.100", inside, inside, 0)).unwrap();
        assert_eq!(b["empty"], was);
        assert_eq!((&b["used"]["n"], &b["materials"][0]["amount"]), (&json!(0.002), &json!(0.25)));
        // A box of materials moved by hand changes what is in it.
        let rows = shift("09", inside, bag, 1).replace("Demo_Medpen_01", "Carryable_2H_Commodity_Metal_Demo");
        let (b, _) = read(&stock, rows).unwrap();
        assert!(b["changed"] == true && stock.inside()[0].doubt);
        let (b, _) = read(&stock, over("20.000", station, inside, 0)).unwrap();
        assert!(b["materials"].as_array().unwrap().is_empty() && stock.inside().is_empty());
    }
    /// As on 25 December: ice into a Stor*All at the station, and the box seen
    /// on a ship later.
    #[test]
    fn boxes_of_materials_moved_by_hand() {
        assert_eq!(boxful("Carryable_2H_FL_EighthSCU_Commodity_Mineral_Pressurized_Ice"), Some(("Pressurized Ice".into(), 125)));
        assert_eq!(boxful("Carryable_TBO_FL_16SCU_Commodity_Metal_Iron"), Some(("Iron".into(), 16_000)));
        assert_eq!(boxful("Carryable_TBO_InventoryContainer_8SCU"), None);
        let stock = Stock::open(true);
        let mut book = Book::default();
        let full = Crate { size: "8 SCU".into(), seen: Some(10), station: Some("501".into()), empty: Some(5), ..Default::default() };
        book.boxes.insert("42".into(), full);
        let mut step = |at: i64, class: &str, from: &str, to: &str| {
            for (end, place, n) in [(0, from, -1), (1, to, 1)] {
                let m = Move { at, class: class.into(), place: place.into(), n, how: How::Move };
                book.moves.insert(format!("{at}-7-{end}"), m);
            }
        };
        let (small, large) = ("Carryable_2H_FL_EighthSCU_Commodity_Mineral_Demo_Ice", "Carryable_TBO_FL_1SCU_Commodity_Mineral_Demo_Ice");
        step(20, small, "501", "box-42");
        step(21, small, "501", "box-42");
        step(22, large, "501", "box-42");
        step(23, small, "box-42", "501");
        // Of a size that was never scanned here.
        step(24, "Carryable_TBO_FL_2SCU_Commodity_Mineral_Demo_Ice", "501", "box-42");
        *stock.book.lock().unwrap() = book;
        let kind = |quality, amount, size, n, at| Kind { place: "501".into(), name: "Demo Ice".into(), quality: Some(quality), amount, size, n, at };
        let whole = |at| Material { place: "501".into(), name: "Demo Ice".into(), quality: Some(500), amount: 79 * 9 + 230 * 2, boxes: 11, at };
        // Scanned before the moves: they come off.
        let mut all = vec![whole(15)];
        let held = stock.shift(&mut all, &[kind(500, 79, 125, 9, 15), kind(500, 230, 1000, 2, 15)], false);
        assert_eq!((all[0].amount, all[0].boxes), (79 * 8 + 230, 9));
        assert_eq!((held.len(), held[0].amount, held[0].quality, held[0].doubt), (1, 309_000, Some(500), false));
        // Scanned after them: the station is right as it is, and the box has the same.
        let mut all = vec![whole(30)];
        let held = stock.shift(&mut all, &[kind(500, 79, 125, 9, 30), kind(500, 230, 1000, 2, 30)], false);
        assert_eq!((all[0].amount, held[0].amount), (79 * 9 + 230 * 2, 309_000));
        // Two kinds of one size: which one went in is not certain.
        let held = stock.shift(&mut vec![], &[kind(500, 79, 125, 9, 30), kind(730, 60, 125, 1, 30)], false);
        assert!(held[0].doubt && held[0].quality == Some(500));
        // On a ship it is of no use at the station.
        stock.book.lock().unwrap().boxes.get_mut("42").unwrap().aboard = Some((40, "Drake Corsair".into()));
        assert!(stock.shift(&mut vec![whole(15)], &[kind(500, 79, 125, 9, 15)], false).is_empty());
        assert_eq!(stock.view(&[])["boxes"][0]["aboard"]["ship"], "Drake Corsair");
        assert_eq!(stock.naming(small), "Demo Ice, 1/8 SCU box");
        // Listed at a station again.
        stock.book.lock().unwrap().boxes.get_mut("42").unwrap().seen = Some(50);
        assert_eq!(stock.shift(&mut vec![], &[kind(500, 79, 125, 9, 15)], false).len(), 1);
    }
    #[cfg(feature = "screen")]
    #[test]
    #[ignore = "Reads all logs of this PC into a copy and prints the boxes"]
    fn local_boxes() {
        let dir = std::env::var("DOGLEG_COPY").unwrap();
        let stock = Stock::at(Box::leak(format!("{dir}/inventory-live.json").into_boxed_str()));
        let logs = std::env::var("DOGLEG_LOGS").unwrap();
        let mut files: Vec<_> = fs::read_dir(format!("{logs}/logbackups")).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort_by_key(|p| fs::metadata(p).unwrap().modified().unwrap());
        files.push(format!("{logs}/Game.log").into());
        for file in files {
            let mut reader = Reader { known: stock.known(), ..Default::default() };
            if reader.follow(&file).is_ok() { let _ = stock.add(&reader, None); }
        }
        let holds = crate::cargo::Cargo::at(&format!("{dir}/materials-live.json"));
        let (mut all, kinds) = (holds.stock(), holds.kinds());
        let was: BTreeMap<_, _> = all.iter().map(|m| ((m.place.clone(), m.name.clone(), m.quality), m.amount)).collect();
        let held = stock.shift(&mut all, &kinds, true);
        for m in &all {
            let was = was.get(&(m.place.clone(), m.name.clone(), m.quality)).copied().unwrap_or(0);
            if was != m.amount { println!("MOVED {} {:?} {was} to {}", m.name, m.quality, m.amount); }
        }
        for h in held { println!("HELD {} {} {:?} {} at {} doubt {}", h.name, h.material, h.quality, h.amount, h.place, h.doubt); }
        for b in stock.view(&[])["boxes"].as_array().unwrap() {
            println!("BOX {} {} aboard {} put {} station {} opened {} empty {} loaded {} moves {}", b["name"], b["size"], b["aboard"], b["put"], b["station"], b["opened"], b["empty"], b["loaded"], b["moves"][0]);
        }
    }
    #[test]
    fn things_left_in_a_ship() {
        assert_eq!(ship("PersonalStorage_ESPR_Prowler_CoPilot").unwrap(), "Prowler CoPilot");
        assert_eq!(ship("rsi_aurora_mk2_personal_storage").unwrap(), "Aurora Mk2");
        assert_eq!(ship("PersonalStorage_Template").unwrap(), "Unnamed ship");
        assert_eq!(ship("PersonalStorage_Template-001").unwrap(), "Unnamed ship");
        assert_eq!(ship("PersonalStorage_DRAK_Corsair-Crew_A").unwrap(), "Corsair Crew A");
        assert_eq!(ship("PersonalStorage_GLSN_Shiv-000").unwrap(), "Shiv 000");
        assert!(ship("rrs_combat_heavy_backpack_01").is_none());
        let stock = Stock::open(true);
        let line = |s: &str, tag: &str, rest: &str| format!("<2026-12-24T19:01:{s}Z> [Notice] <{tag}> {rest} \n");
        let open = |s: &str, id: &str| line(s, "Inventory Token Flow", &format!("Requesting access token for User[Pilot, 1] on Inventory[PersonalStorage_DRAK_Clipper, {id}]"));
        let done = |s: &str| line(&format!("{s}.700"), "Player Inventory Request Complete", &format!("Request[{s}] for 'Pilot' [1] Type[Move] Result[Succeed] Item[0] CanLockQueue[Yes]."));
        let store = |s: &str, class: &str| {
            line(&format!("{s}.100"), "StoreItem", &format!("Request[{s}] store 'x' [5] by 'Pilot' [1] To Inventory[INVALID] Class[{class}] Rank[a] ItemsCount[1]"))
                + &line(&format!("{s}.200"), "Inventory Mgmt Request Queued", &format!("Queued Request[{s}] Type[Store] for 'Pilot' [1] Source Inventory[INVALID] Target Inventory[800000000011:Container:0]. Source[NULL] amount[0] rank[]. Target[NULL] amount[0] rank[a]. Item[x] action[None]."))
                + &done(s)
        };
        let home = |s: &str| line(&format!("{s}.200"), "Inventory Mgmt Request Queued", &format!("Queued Request[{s}] Type[Move] for 'Pilot' [1] Source Inventory[800000000011:Container:0] Target Inventory[1:Location:501]. Source[Demo_Rifle_01] amount[1] rank[a]. Target[NULL] amount[0] rank[b]. Item[NONE] action[None].")) + &done(s);
        let read = |rows: String| {
            let mut reader = Reader::default();
            rows.lines().for_each(|r| reader.observe(r));
            stock.add(&reader, None).unwrap();
            stock.view(&[])
        };
        let before = stock.view(&[])["items"].as_array().unwrap().len();
        let view = read(open("01.000", "800000000011") + &store("02", "Demo_Rifle_01") + &store("03", "Demo_Backpack_01") + &store("04", "Demo_Backpack_01"));
        let clipper = |view: &Value| view["ships"].as_array().unwrap().iter().find(|s| s["id"] == "800000000011").cloned();
        let ship = clipper(&view).unwrap();
        assert_eq!((&ship["name"], &ship["newer"]), (&json!("Clipper"), &json!(false)));
        assert_eq!((&ship["items"][0]["name"], &ship["items"][0]["n"], &ship["items"][1]["n"]), (&json!("Demo Backpack 01"), &json!(2), &json!(1)));
        // A ship is no station, so its things are in no station's list.
        assert_eq!(view["items"].as_array().unwrap().len(), before);
        // Brought home, and another ship of that kind used since.
        let view = read(open("05.000", "800000000011") + &home("06") + &open("08.000", "800000900012"));
        let ship = clipper(&view).unwrap();
        assert_eq!((ship["items"].as_array().unwrap().len(), &ship["newer"]), (1, &json!(true)));
        assert_eq!(row(&view, "501", "Demo_Rifle_01")["in"], 1);
        assert!(!view.to_string().contains("Pilot"));
        // A lost ship takes its things along. One that may be another only casts doubt.
        let at = |t: &str| earnings::stamp(&format!("2026-12-24T{t}.000Z")).unwrap();
        let gone = |hull, sure, at| Gone { at, hull, ship: "Drake Clipper".into(), why: "was destroyed", sure };
        stock.lost(vec![gone(Some(800000000100), true, at("01:00:00"))]);
        assert!(clipper(&stock.view(&[])).unwrap()["doubt"].is_null(), "before the things went in");
        stock.lost(vec![gone(Some(800000000100), false, at("20:00:00"))]);
        assert_eq!(clipper(&stock.view(&[])).unwrap()["doubt"]["why"], "was destroyed");
        stock.lost(vec![gone(None, true, at("20:00:00"))]);
        assert!(clipper(&stock.view(&[])).unwrap()["doubt"].is_object());
        stock.lost(vec![gone(Some(800000000100), true, at("20:00:00"))]);
        let view = stock.view(&[]);
        assert!(clipper(&view).is_none());
        assert_eq!((&view["gone"][0]["id"], &view["gone"][0]["lost"]["why"]), (&json!("800000000011"), &json!("was destroyed")));
        stock.lost(vec![]);
        assert!(stock.call("800000000011", None, Some(earnings::stamp("2026-12-24T20:00:00.000Z").unwrap())).unwrap());
        assert!(clipper(&stock.view(&[])).is_none());
    }
    #[test]
    fn gear_left_in_another_hull() {
        assert!(alike("Prowler CoPilot", "Esperia Prowler Utility") && !alike("Unnamed ship", "Unnamed ship"));
        let stock = Stock::open(true);
        let at = |t: &str| earnings::stamp(&format!("2026-12-24T{t}.000Z")).unwrap();
        let note = |t: &str, text: &str| format!("<2026-12-24T{t}.000Z> [Notice] <SHUDEvent_OnNotification> Added notification \"You have {text} 'Drake Clipper : Pilot'.\n");
        let open = |t: &str, id: &str| format!("<2026-12-24T{t}.000Z> [Notice] <Inventory Token Flow> Requesting access token for User[Pilot, 1] on Inventory[PersonalStorage_DRAK_Clipper, {id}] \n");
        let place = |t: &str, landing: &str| format!("<2026-12-24T{t}.000Z> [Notice] <Update Inventory Location> Player [Pilot] is changing location. Landing [1] -> [{landing}]. Location [1] -> [777]. Pending [0] \n");
        // The sample has gear in the Clipper with storage 900000000051.
        let run = |rows: String, seat: &str, now: &str| {
            let mut reader = stock.reader.lock().unwrap();
            *reader = Reader::default();
            rows.lines().for_each(|r| reader.observe(r));
            drop(reader);
            stock.sit(seat, at(now));
            stock.reminder(at(now)).map(|r| {
                assert!(r["text"].as_str().unwrap().contains("Demo Backpack 01"));
                r["title"].as_str().unwrap().to_owned()
            })
        };
        let join = note("10:00:00", "joined channel");
        let title = |t: &str| Some(format!("You left gear in {t} Clipper"));
        assert_eq!(run(join.clone(), "", "10:00:05"), title("a"));
        assert_eq!(run(join.clone(), "", "10:05:00"), None);
        // The seat or an opened storage tells which one it is.
        assert_eq!(run(join.clone(), "DRAK_Clipper_Pilot_Seat_900000000451", "10:05:00"), title("this"));
        assert_eq!(run(join.clone(), "DRAK_Clipper_Pilot_Seat_100000007040", "10:05:00"), title("another"));
        assert_eq!(run(join.clone(), "AEGS_Gladius_Seat_Pilot_100000007040", "10:05:00"), None);
        let known = join.clone() + &open("10:01:00", "900000000051");
        assert_eq!(run(known.clone(), "", "10:01:30"), title("this"));
        // Out in space it is a warning, at a station the ship is safe.
        let out = |landing: &str| known.clone() + &place("10:02:00", landing) + &note("10:03:00", "left the channel");
        assert_eq!(run(out("0"), "", "10:03:05"), title("the"));
        assert_eq!(run(out("0"), "", "10:06:00"), None);
        assert_eq!(run(out("501"), "", "10:03:05"), None);
        assert_eq!(run(join.replace("Clipper", "Corsair"), "", "10:00:05"), None);
        assert_eq!(listing(&[&json!({"items":[{"name":"A","n":2},{"name":"B","n":1},{"name":"C","n":1},{"name":"D","n":1}]})]), "2 A, B, C and 1 more");
    }
    #[test]
    fn cargo_on_a_ship() {
        let pod = "Cryopod (Living Vanduul)";
        let steps = "Deliver 0/5 of Cryopod (Living Vanduul) to Nyx - Pyro Jump Point";
        assert_eq!(delivery(steps), Some((pod.into(), 5)));
        assert_eq!(delivery("Deliver 0/12 SCU of Tungsten to Levski"), None);
        let stock = Stock::open(true);
        let note = |at: &str, text: &str, id: &str| {
            format!("<2026-12-24T22:{at}.000Z> [Notice] <SHUDEvent_OnNotification> Added notification \"{text}: \" [2] to queue. New queue size: 1, MissionId: [{id}], ObjectiveId: [{id}-1] [Team_X]\n")
        };
        let join = |at: &str, ship: &str| format!("<2026-12-24T22:{at}.000Z> [Notice] <SHUDEvent_OnNotification> Added notification \"You have joined channel '{ship} : Pilot'.\n");
        let read = |rows: String| {
            let mut reader = Reader::default();
            rows.lines().for_each(|r| reader.observe(r));
            stock.add(&reader, None).unwrap();
        };
        let end = |at: &str, id: &str, state: &str| {
            format!("<2026-12-24T22:{at}.000Z> [Notice] <MissionEnded> Received MissionEnded push message for: mission_id {id} - mission_state MISSION_STATE_{state} [Team_X]\n")
        };
        let up = "<2026-12-24T22:16:28.507Z> [Notice] <CEntityComponentFreightElevatorUIProvider::FillUnstowRequest> [FreightElevatorKioskUIProvider] Kiosk[1] - Processed bindings into transfer request - Entities: 1, Location: 501 - RequestId: 2, ItemBank: 0 [Cargo]\n";
        let at = |t: &str| earnings::stamp(&format!("2026-12-24T22:{t}.000Z")).unwrap();
        read(up.to_owned() + &join("20:05", "Drake Corsair") + &join("33:39", "Anvil Pisces"));
        let cases = || Cases::from([(("501".into(), pod.into()), (16, at("00:00")))]);
        let dock = stock.dock(cases(), at("40:00"));
        assert_eq!((&dock["ship"], &dock["raised"]["place"]), (&json!("Drake Corsair"), &json!("501")));
        let add = |n| Loaded::Add { ship: "Drake Corsair".into(), name: pod.into(), n, place: "501".into() };
        assert!(stock.load(add(15), at("40:00")).unwrap());
        assert_eq!(stock.ashore(cases()).values().next().unwrap().0, 1);
        // A later scan has already missed them.
        assert_eq!(stock.ashore([(("501".into(), pod.into()), (1, at("50:00")))].into()).len(), 1);
        let left = || stock.view(&[])["ships"].as_array().unwrap().iter().find(|s| s["cargo"] == true).map(|s| s["items"][0]["n"].clone());
        assert_eq!(left(), Some(json!(15)));
        assert!(stock.load(Loaded::Skip(at("16:28") + 507), 0).unwrap());
        let dock = stock.dock(cases(), at("40:00"));
        assert_eq!((&dock["raised"], &dock["ship"]), (&Value::Null, &json!("Anvil Pisces")));
        // A contract takes its five once it is complete, however often that is read.
        let run = note("41:00", &format!("New Objective: {steps}"), "a") + &note("42:00", "New Objective: Deliver 0/5 of Other to Nyx", "b");
        read(run.clone());
        assert_eq!(left(), Some(json!(15)));
        for _ in 0..2 {
            read(run.clone() + &end("49:00", "b", "ABANDONED") + &end("50:00", "a", "COMPLETED"));
            assert_eq!(left(), Some(json!(10)));
        }
        // The rest went back, so only the five handed in are missing.
        assert!(stock.load(Loaded::Back("Drake Corsair".into()), 0).unwrap());
        assert_eq!((left(), stock.ashore(cases()).values().next().unwrap().0), (None, 11));
        // Gone is gone from the station too.
        assert!(stock.load(add(3), at("55:00")).unwrap());
        assert!(stock.call("hold-Drake Corsair", None, Some(at("56:00"))).unwrap());
        assert_eq!((left(), stock.ashore(cases()).values().next().unwrap().0), (None, 8));
        assert!(!stock.call("hold-Other", None, Some(1)).unwrap());
        assert!(!stock.view(&[]).to_string().contains("Pilot"));
    }
    #[test]
    fn cargo_down_the_elevator() {
        let pod = "Demo Cryopod";
        let stock = Stock::open(true);
        let at = |t: &str| earnings::stamp(&format!("2026-12-24T22:{t}.000Z")).unwrap();
        let line = |t: &str, kind: &str, rest: &str| format!("<2026-12-24T22:{t}.000Z> [{kind}] <{rest}\n");
        let screen = |t: &str, text: &str| line(t, "Notice", &format!("InventoryManagement> Freight Inventory Grid Requesting Inventory[1:Location:502] for Player[Pilot]: Search Text:[{text}]. "));
        let on_it = |t: &str| line(t, "Error", "CargoSystemUtilities::FindBoxSize> Item class [Demo_Cryopod] does not have a resource container ");
        let moves = |t: &str, to: &str| line(t, "Notice", &format!("CSCLoadingPlatformManager::OnLoadingPlatformStateChanged> [Loading Platform] Loading Platform Manager [LoadingPlatformManager_FreightElevator_Util_HangarMedium] Platform state changed to {to}Platform "));
        let up = |t: &str| line(t, "Notice", "CEntityComponentFreightElevatorUIProvider::FillUnstowRequest> Kiosk[1] - Processed bindings into transfer request - Entities: 1, Location: 502 - RequestId: 2, ItemBank: 0 [Cargo]");
        let read = |rows: String| {
            let mut reader = Reader::default();
            rows.lines().for_each(|r| reader.observe(r));
            stock.add(&reader, None).unwrap();
        };
        let cases = || Cases::from([(("502".into(), pod.into()), (9, at("00:00"))), (("502".into(), "Demo Box".into()), (2, at("00:00")))]);
        let dock = |t: &str| stock.dock(cases(), at(t));
        // The search at the elevator names what came up.
        read(screen("10:00", "") + &screen("10:03", "CRYO") + &up("10:10"));
        assert_eq!((&dock("11:00")["raised"]["sought"], &dock("11:00")["raised"]["found"]), (&json!("CRYO"), &json!([pod])));
        read(screen("12:00", "cryo") + &screen("12:03", "") + &up("12:10"));
        assert_eq!(dock("13:00")["raised"]["found"], json!([]));
        let add = |name: &str, n| Loaded::Add { ship: "Drake Corsair".into(), name: name.into(), n, place: "502".into() };
        assert!(dock("13:00")["lowered"].is_null());
        assert!(stock.load(add(pod, 6), at("13:00")).unwrap());
        assert!(stock.load(Loaded::Skip(at("12:10")), 0).unwrap());
        // Not the player's own elevator, or its screen was opened long before.
        read(moves("20:00", "Lowering"));
        read(screen("20:00", "") + &moves("21:01", "Lowering"));
        assert!(dock("22:00")["lowered"].is_null());
        read(screen("23:00", "") + &on_it("23:00") + &moves("23:06", "Lowering"));
        assert!(dock("23:10")["lowered"].is_null(), "a contract may still take it");
        assert_eq!(dock("23:30")["lowered"], json!({"at":at("23:06"),"place":"502","named":[pod]}));
        let off = |n, place: &str, time: Option<i64>| Loaded::Off { ship: "Drake Corsair".into(), name: pod.into(), n, place: place.into(), at: time };
        let count = |cases: Cases, place: &str| stock.ashore(cases).get(&(place.into(), pod.into())).map(|c| c.0);
        assert_eq!(count(cases(), "502"), Some(3));
        assert!(!stock.load(off(7, "502", None), at("24:00")).unwrap(), "more than there are");
        assert!(!stock.load(off(1, "999", None), at("24:00")).unwrap());
        assert!(stock.load(off(2, "502", Some(at("23:06"))), at("24:00")).unwrap());
        assert_eq!(count(cases(), "502"), Some(5));
        // A scan after the elevator went down has them already.
        assert_eq!(count([(("502".into(), pod.into()), (5, at("23:30")))].into(), "502"), Some(5));
        assert_eq!(count([(("502".into(), "Demo Box".into()), (2, at("23:30")))].into(), "502"), None);
        // Another station than the one it came from, which was never scanned.
        assert!(stock.load(off(1, "501", None), at("25:00")).unwrap());
        assert_eq!((count(cases(), "501"), count(cases(), "502")), (Some(1), Some(5)));
        assert!(stock.load(Loaded::Kept(at("23:06")), 0).unwrap());
        assert!(dock("26:00")["lowered"].is_null());
        // The game names pods, so this went down without them.
        read(screen("30:00", "") + &moves("30:05", "Lowering"));
        assert!(dock("31:00")["lowered"].is_null());
        // It does not name everything, so with other cargo it could be that.
        assert!(stock.load(add("Demo Box", 1), at("32:00")).unwrap());
        assert_eq!(dock("33:00")["lowered"]["named"], json!([]));
        // What a contract takes needs no question.
        let steps = "SHUDEvent_OnNotification> Added notification \"New Objective: Deliver 0/3 of Demo Cryopod to Nyx: \" [2] to queue. New queue size: 1, MissionId: [a], ObjectiveId: [b] ";
        let end = "MissionEnded> Received MissionEnded push message for: mission_id a - mission_state MISSION_STATE_COMPLETED [Team_X]";
        read(line("40:00", "Notice", steps) + &screen("41:00", "") + &on_it("41:00") + &moves("41:06", "Lowering") + &line("41:12", "Notice", end));
        assert!(dock("42:00")["lowered"].is_null());
        assert!(!stock.view(&[]).to_string().contains("Pilot"));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_trade_with_wikelo() {
        assert_eq!(trade("Need 0/50 of MG Scrip: "), Some(("MG Scrip".into(), 50)));
        assert_eq!(trade("Need 0/12 SCU of Tungsten: "), None);
        let stock = Stock::open(true);
        let line = |t: &str, rest: &str| format!("<2026-12-25T16:{t}.000Z> {rest}\n");
        let note = |t: &str, text: &str, id: &str| line(t, &format!("[Notice] <SHUDEvent_OnNotification> Added notification \"{text}: \" [2] to queue. New queue size: 1, MissionId: [{id}], ObjectiveId: [{id}-1] [Team_X]"));
        let here = line("01:00", "[Notice] <Update Inventory Location> Player [Pilot] is changing location. Landing [0] -> [501]. Location [0] -> [501]. Pending [0] ");
        let up = |t: &str, n: u8| line(t, &format!("[Notice] <CEntityComponentFreightElevatorUIProvider::FillUnstowRequest> Kiosk[1] - Processed bindings into transfer request - Entities: {n}, Location: 501 - RequestId: 2, ItemBank: 0 [Cargo]"));
        let kind = |t: &str, id: &str, def: &str| line(t, &format!("[Notice] <CLocalMissionPhaseMarker::CreateMarker> Creating objective marker: missionId [{id}], generator name [TheCollector], contract [Demo], contractDefinitionId[{def}], objectiveId [a]"));
        let end = |t: &str, id: &str, state: &str| line(t, &format!("[Notice] <MissionEnded> Received MissionEnded push message for: mission_id {id} - mission_state MISSION_STATE_{state} [Team_X]"));
        let earned = |t: &str, what: &str, at: &str| {
            line(t, &format!("[Notice] <SHUDEvent_OnNotification> Added notification \"You've earned: {what}"))
                + &line(t, &format!(" Access it at a Wikelo Emporium Demo Station {at}"))
                + &line(t, &format!("   \"You've earned: {what}"))
                + &line(t, &format!(" Access it at a Wikelo Emporium Demo Station {at}"))
        };
        let deal = |m: &str, id: &str, want: &str, n: u8, state: &str, what: &str, at: &str| {
            note(&format!("{m}:00"), &format!("New Objective: Need 0/50 of {want}"), id)
                + &up(&format!("{m}:10"), n)
                + &end(&format!("{m}:20"), id, state)
                + &earned(&format!("{m}:21"), what, at)
        };
        let lift = "Freight Elevator";
        let net = |name: &str| -> i64 {
            stock.book.lock().unwrap().moves.values().filter(|m| m.class == format!("={name}")).map(|m| m.n).sum()
        };
        let favor = "f6717a7c-115e-4e27-8efe-ec8e01b56487";
        let rows = here.clone()
            + &kind("02:30", "a", favor)
            + &deal("03", "a", "MG Scrip", 1, "COMPLETED", "Wikelo Favor", lift)
            + &deal("05", "b", "MG Scrip", 1, "COMPLETED", "Wikelo Favor", lift)
            // Given up, so nothing went and what came was for something else.
            + &deal("07", "c", "MG Scrip", 1, "ABANDONED", "Wikelo Favor", lift);
        for _ in 0..2 {
            let mut reader = Reader::default();
            rows.lines().for_each(|r| reader.observe(r));
            stock.add(&reader, None).unwrap();
            assert_eq!((net("MG Scrip"), net("Wikelo Favor")), (-100, 2), "read again");
        }
        assert!(stock.book.lock().unwrap().moves.values().filter(|m| m.class.starts_with('=')).all(|m| m.place == "501"));
        // Brought by hand, so it left its place before. A ship is in no storage.
        let mut reader = Reader::default();
        let rows = here.clone() + &deal("10", "d", "Demo Horn", 0, "COMPLETED", "Demo Ship", "Ship Kiosk");
        rows.lines().for_each(|r| reader.observe(r));
        assert!(reader.moves.is_empty());
        // Several things are named by the game's files, when the number fits.
        let many = handins::contracts().iter().find(|c| handins::gives(c["ids"][0].as_str().unwrap()).iter().map(|g| g.1).sum::<i64>() == 21);
        let many = many.unwrap()["ids"][0].as_str().unwrap();
        for (n, sum) in [(21, 21), (7, 0)] {
            let mut reader = Reader::default();
            let rows = here.clone() + &kind("09:00", "e", many) + &deal("10", "e", "Demo Horn", 0, "COMPLETED", &format!("{n} rewards"), lift);
            rows.lines().for_each(|r| reader.observe(r));
            assert_eq!(reader.moves.values().map(|m| m.n).sum::<i64>(), sum);
        }
    }
    #[test]
    fn other_stations_start_empty_after_a_major_patch() {
        let stock = Stock::open(true);
        let put = |id: &str, place: &str, at: i64, n: i64| {
            let m = Move { at, class: "Demo_Coin".into(), place: place.into(), n, how: How::Move };
            stock.book.lock().unwrap().moves.insert(id.into(), m);
        };
        put("a", "502", 50, 7);
        put("b", "502", 300, 20);
        put("c", "501", 310, 4);
        let sessions = json!({"10":{"end":60,"version":"1.0","build":"1"},"200":{"end":400,"version":"1.1","build":"2"}});
        stock.book.lock().unwrap().supplies = serde_json::from_value(json!({"sessions":sessions})).unwrap();
        let name = stock.label("Demo_Coin").trim_start_matches('=').to_owned();
        // Nobody knows yet which station got everything.
        assert!(row(&stock.view(&[]), "502", "Demo_Coin")["count"].is_null());
        let found = [Found { place: "501".into(), name: "Other".into(), n: 1, at: 250, unread: 0, grades: Default::default(), section: "Other".into() }];
        let view = stock.view(&found);
        let count = &row(&view, "502", "Demo_Coin")["count"];
        assert_eq!((&count["now"], &count["from"]), (&json!(20), &json!("start")), "{name}");
        // Where the scan was, a thing it did not read is not known to be zero.
        assert!(row(&view, "501", "Demo_Coin")["count"].is_null());
    }
    #[test]
    fn bought_into_a_bag() {
        let stock = Stock::open(true);
        let line = |s: &str, tag: &str, rest: &str| format!("<2026-12-24T18:36:{s}Z> [Notice] <{tag}> {rest} \n");
        let ui = "CEntityComponentShopUIProvider";
        let buy = |s: &str, class: &str| {
            line(&format!("{s}.000"), &format!("{ui}::SendShopBuyRequest"), &format!("Sending SShopBuyRequest - playerId[1] shopId[2] shopName[Demo] kioskId[7] client_price[293.000000] itemClassGUID[a] itemName[{class}] quantity[20]"))
                + &line(&format!("{s}.500"), &format!("{ui}::RmShopFlowResponse"), "Received ShopFlowResponse - playerId[1] shopId[2] shopName[Demo] kioskId[7] kioskState[BuyRequestProcessing] result[Success] type[Buying]")
        };
        let bag = |s: &str| line(s, "Query Inventory", "Request[61] Inventory[77:Container:0]");
        let mut reader = Reader { here: Some("501".into()), ..Default::default() };
        let mut read = |rows: String| {
            rows.lines().for_each(|r| reader.observe(r));
            stock.add(&reader, None).unwrap();
            stock.view(&[])
        };
        // The bag opened a while later is no sign of where it went.
        let view = read(buy("01", "Demo_Pistol_Mag") + &bag("05.000"));
        assert_eq!(row(&view, "501", "Demo_Pistol_Mag")["in"], 20);
        // Kept as at the station until the shop reads the bag.
        assert_eq!(row(&read(buy("10", "Demo_Smg_Mag")), "501", "Demo_Smg_Mag")["in"], 20);
        assert!(row(&read(bag("10.510")), "501", "Demo_Smg_Mag").is_null());
        // The next purchase at that screen has no such line.
        assert!(row(&read(buy("20", "Demo_Lmg_Mag")), "501", "Demo_Lmg_Mag").is_null());
    }
    #[test]
    fn a_count_follows_later_moves() {
        let stock = Stock::open(true);
        let at = |s| earnings::stamp(s).unwrap();
        let pens = |stock: &Stock| row(&stock.view(&[]), "501", "Demo_Medpen_01")["count"].clone();
        assert!(pens(&stock).is_null());
        // Counted between the five in and the two out.
        let noon = at("2026-12-20T18:03:30.000Z");
        assert!(stock.count("501", "Demo_Medpen_01", Some(20), noon, &[]).unwrap());
        assert_eq!(pens(&stock)["now"], 18);
        assert!(stock.count("501", "Demo_Medpen_01", Some(1), noon, &[]).unwrap());
        assert_eq!((&pens(&stock)["now"], &pens(&stock)["short"]), (&json!(0), &json!(true)));
        assert!(stock.count("501", "Demo_Medpen_01", None, noon, &[]).unwrap());
        assert!(pens(&stock).is_null());
        assert!(!stock.count("501", "Absent", Some(1), noon, &[]).unwrap());
    }
    #[test]
    fn the_scan_gives_the_start() {
        let stock = Stock::open(true);
        let at = |s| earnings::stamp(s).unwrap();
        let found = |name: &str, n, s| Found { place: "501".into(), section: "Medical".into(), name: name.into(), n, unread: 0, grades: Default::default(), at: at(s) };
        let noon = "2026-12-20T18:03:30.000Z";
        let found = [found("Demo Medpen 01", 13, noon), found("Demo Shirt", 2, noon)];
        let of = |item: &str| row(&stock.view(&found), "501", item)["count"].clone();
        // Two came out after the scan.
        let pens = of("Demo_Medpen_01");
        assert_eq!((&pens["now"], &pens["from"]), (&json!(11), &json!("scan")));
        assert_eq!(of("=Demo Shirt")["now"], 2);
        // The later of the scan and the player's own count is the start.
        assert!(stock.count("501", "Demo_Medpen_01", Some(50), at(noon) - 1, &found).unwrap());
        assert_eq!(of("Demo_Medpen_01")["now"], 11);
        assert!(stock.count("501", "Demo_Medpen_01", Some(50), at(noon) + 1, &found).unwrap());
        assert_eq!((&of("Demo_Medpen_01")["now"], &of("Demo_Medpen_01")["from"]), (&json!(48), &json!("you")));
        assert!(stock.count("501", "=Demo Shirt", Some(5), at(noon) + 1, &found).unwrap());
        assert_eq!(of("=Demo Shirt")["now"], 5);
        assert!(!stock.count("501", "=Absent", Some(5), 1, &found).unwrap());
        // Only what has a count, and none that ran out.
        assert!(stock.count("501", "Demo_Medpen_01", Some(0), at(noon) + 10_000_000, &found).unwrap());
        assert_eq!(
            owned(&stock.view(&found)),
            [json!({"name":"Demo Shirt","n":5,"place":"Levski","unread":0,"at":at(noon) + 1,"section":"Medical"})]
        );
    }
    #[test]
    fn a_patch_moves_it_all_to_one_station() {
        let dir = std::env::temp_dir().join(format!("dogleg-patch-{}", rand::random::<u64>()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("inventory-live.json");
        let stock = Stock { names: false, ..Stock::at(path.to_str().unwrap()) };
        let mut reader = Reader::default();
        SAMPLE.lines().for_each(|row| reader.observe(row));
        stock.add(&reader, None).unwrap();
        let at = |s| earnings::stamp(s).unwrap();
        let old = |place: &str, name: &str, n| Found {
            place: place.into(), section: String::new(), name: name.into(), n, unread: 0, grades: Default::default(), at: at("2026-12-22T00:00:00.000Z"),
        };
        let mut found = vec![
            old("501", "Demo Medpen 01", 10), old("502", "Demo Medpen 01", 4),
            old("501", "Demo Rifle Mag", 9), old("502", "Demo Shirt", 1), old("502", "Demo Boots", 2),
        ];
        // The same version again asks nothing.
        assert!(stock.view(&found)["patch"].is_null());
        assert!(!stock.settle(Some("502"), true, &found).unwrap());
        // A new version, and one pen taken out there since.
        let next = SAMPLE.lines().take(5).map(|r| {
            r.replace("5.0.0", "5.1.0").replace("2026-12-20", "2026-12-28").replace("501", "502")
                .replace("[77:Container:0]", "[x]").replace("[1:Location:502]. Source", "[y]. Source")
                .replace("Source Inventory[x]", "Source Inventory[1:Location:502]").replace("amount[5]", "amount[1]")
        });
        let mut reader = Reader::default();
        next.for_each(|row| reader.observe(&row));
        stock.add(&reader, None).unwrap();
        // The boots were counted again after it.
        found.push(Found { place: "502".into(), section: String::new(), name: "Demo Boots".into(), n: 7, unread: 0, grades: Default::default(), at: at("2026-12-29T00:00:00.000Z") });
        found.remove(4);
        let patch = stock.view(&found)["patch"].clone();
        assert_eq!((&patch["version"], &patch["suggest"]), (&json!("5.1"), &json!("502")));
        assert_eq!((&patch["kept"], &patch["gone"]), (&json!(2), &json!(1)));
        assert!(!stock.settle(Some("999"), true, &found).unwrap(), "no such place");
        let was = fs::read(&path).unwrap();
        assert!(stock.settle(Some("502"), true, &found).unwrap());
        assert_eq!(fs::read(dir.join("inventory-live-before-answer-5.1.json")).unwrap(), was);
        let view = stock.view(&found);
        assert!(view["patch"].is_null());
        let mut now: Vec<_> = owned(&view).iter().map(|o| format!("{} {}", o["name"], o["n"])).collect();
        now.sort();
        assert_eq!(now, ["\"Demo Boots\" 7", "\"Demo Medpen 01\" 13", "\"Demo Shirt\" 1"]);
        assert!(view["items"].as_array().unwrap().iter().all(|i| i["place"] == "502" || i["count"].is_null()));
        assert!(!stock.settle(Some("501"), true, &found).unwrap(), "answered once");
        // A hotfix changes the build only. Nothing moved, supplies are gone.
        let log = dir.join("Game.log");
        let day = |d: &str, build: &str| {
            format!("<2026-12-{d}T18:00:00.000Z> FileVersion: {build}\n<2026-12-{d}T18:00:00.001Z> Branch: sc-alpha-5.1.0\n{}", " ".repeat(200) + "\n")
        };
        found[2].at = at("2026-12-30T00:00:00.000Z");
        fs::write(&log, day("29", "5.1.1.1")).unwrap();
        stock.live(&log);
        let was = fs::read(&path).unwrap();
        fs::write(&log, day("31", "5.1.1.2")).unwrap();
        stock.live(&log);
        assert_eq!(fs::read(dir.join("inventory-live-before-5.1.1.2.json")).unwrap(), was);
        let patch = stock.view(&found)["patch"].clone();
        assert_eq!((&patch["version"], &patch["major"]), (&json!("5.1.1.2"), &json!(false)));
        // The hotfix is the last patch, but ships were emptied at the one before.
        let first = Some(at("2026-12-28T18:00:00.000Z"));
        assert_eq!(stock.book.lock().unwrap().supplies.upgraded(), first);
        let mag = |stock: &Stock| row(&stock.view(&found), "501", "Demo_Rifle_Mag")["count"]["now"].clone();
        let before = owned(&stock.view(&found)).len();
        assert_eq!(mag(&stock), 9);
        assert!(stock.settle(None, true, &found).unwrap());
        assert!(mag(&stock).is_null());
        assert_eq!(owned(&stock.view(&found)).len(), before - 1);
        let _ = fs::remove_dir_all(dir);
    }
    #[test]
    fn each_log_counts_once() {
        let dir = std::env::temp_dir().join(format!("dogleg-inventory-{}", rand::random::<u64>()));
        fs::create_dir_all(dir.join("logbackups")).unwrap();
        let (log, old) = (dir.join("Game.log"), dir.join("logbackups/one.log"));
        let path = dir.join("inventory-live.json");
        let path = path.to_str().unwrap();
        fs::write(&log, SAMPLE).unwrap();
        let before = {
            let stock = Stock::at(path);
            stock.live(&log);
            stock.live(&log);
            stock.view(&[])
        };
        assert_eq!(row(&before, "501", "Demo_Medpen_01")["in"], 5);
        // The session ends, and the game keeps its log under another name.
        fs::copy(&log, &old).unwrap();
        let hour = std::time::SystemTime::now() - Duration::from_secs(3600);
        fs::File::options().write(true).open(&old).unwrap().set_modified(hour).unwrap();
        let stock = Stock::at(path);
        stock.backups(&dir.join("logbackups"));
        assert_eq!(stock.view(&[]), before);
        assert!(stock.book.lock().unwrap().read.contains("one.log"));
        // A damaged list is set aside.
        fs::write(path, "{").unwrap();
        assert!(Stock::at(path).book.lock().unwrap().moves.is_empty());
        assert!(fs::read_dir(&dir).unwrap().flatten().any(|f| {
            f.file_name().to_string_lossy().contains("unreadable")
        }));
        let _ = fs::remove_dir_all(dir);
    }
    #[test]
    fn place_names() {
        let name = |s| title(Some(s));
        assert_eq!(name("TheCollectorAsteroid_Stanton4"), "Wikelo Emporium Kinga Station");
        assert_eq!(name("RR_CRU_L1"), "CRU-L1");
        assert_eq!(name("RR_CRU_LEO"), "Seraphim Station");
        assert_eq!(name("Stanton1_Lorville"), "Lorville");
        assert_eq!(name("RR_JP_StantonMagnus"), "Stanton to Magnus gateway");
        assert_eq!(title(None), "Unnamed place");
        assert_eq!(tidy("Harvestable_Trophy_1H_QuasigrazerEgg_Grassland"), "Quasigrazer Egg Grassland");
        assert_eq!(tidy("klwe_smg_energy_01"), "Klwe smg energy 01");
    }
    #[test]
    #[ignore = "Reads copies of this PC's own list and scan, from the Dogleg folder"]
    fn local_join() {
        let book: Book = serde_json::from_slice(&fs::read(".local/inventory-live.json").unwrap()).unwrap();
        let stock = Stock { path: None, book: Mutex::new(book), names: true, ..Stock::open(true) };
        let found = crate::scan::Scan::open(false).found();
        let view = stock.view(&found);
        for i in view["items"].as_array().unwrap().iter().filter(|i| !i["count"].is_null()) {
            println!("{} | {} | {} | {}", i["name"], i["item"], i["count"], i["moves"].as_array().unwrap().len());
        }
        println!("{} read, {} rows", found.len(), view["items"].as_array().unwrap().len());
        println!("last patch {:?}, asks {}", stock.book.lock().unwrap().supplies.patched().map(|p| (p.build.to_owned(), p.at, p.major)), view["patch"]);
        println!("{} names are wiped by a patch", names::of(supplies::wiped).len());
    }
    #[test]
    #[ignore = "reads the player's own logs"]
    fn local_hulls() {
        let live = std::env::var("DOGLEG_LIVE").expect("the LIVE folder");
        let mut book: Book = serde_json::from_slice(&fs::read(".local/inventory-live.json").unwrap()).unwrap();
        // As if the player had not cleared anything.
        book.ships.values_mut().for_each(|s| s.empty = None);
        let stock = Stock::open(true);
        *stock.book.lock().unwrap() = book;
        let mut logs: Vec<_> = fs::read_dir(Path::new(&live).join("logbackups")).unwrap().flatten().map(|f| f.path()).collect();
        logs.sort_by_key(|p| fs::metadata(p).unwrap().modified().unwrap());
        logs.drain(..logs.len() - 4);
        logs.push(Path::new(&live).join("Game.log"));
        for log in logs {
            *stock.reader.lock().unwrap() = Reader::default();
            let mut last = Value::Null;
            for row in String::from_utf8_lossy(&fs::read(log).unwrap()).lines() {
                let Some(at) = row.strip_prefix('<').and_then(|r| r.split_once('>')).and_then(|r| earnings::stamp(r.0)) else { continue };
                stock.reader.lock().unwrap().observe(row);
                if !["channel", "PersonalStorage"].iter().any(|w| row.contains(w)) {
                    continue;
                }
                stock.add(&stock.reader.lock().unwrap(), None).unwrap();
                let r = stock.reminder(at + 1000);
                if let Some(r) = r.filter(|r| r["id"] != last) {
                    println!("{} {} | {} | {}", &row[12..20], r["title"], r["text"], r["note"]);
                    last = r["id"].clone();
                }
            }
        }
    }
    #[test]
    #[ignore = "reads the player's own logs"]
    fn local_lifts() {
        let live = std::env::var("DOGLEG_LIVE").expect("the LIVE folder");
        let mut logs: Vec<_> = fs::read_dir(Path::new(&live).join("logbackups")).unwrap().flatten().map(|f| f.path()).collect();
        logs.sort_by_key(|p| fs::metadata(p).unwrap().modified().unwrap());
        logs.drain(..logs.len() - 14);
        logs.push(Path::new(&live).join("Game.log"));
        for log in logs {
            let mut reader = Reader::default();
            for row in String::from_utf8_lossy(&fs::read(log).unwrap()).lines() {
                let was = (reader.lowered.at, reader.raised.at);
                reader.observe(row);
                if reader.lowered.at != was.0 {
                    let named: Vec<_> = reader.lowered.named.iter().map(|c| names::exact(c)).collect();
                    println!("{} down at {}, on it {named:?}", &row[6..20], reader.lowered.place);
                }
                if reader.raised.at != was.1 {
                    println!("{} up at {}, searched {:?}", &row[6..20], reader.raised.place, reader.raised.sought);
                }
            }
        }
    }
    #[test]
    #[ignore = "Reads this PC's own logs into a copy of its list"]
    fn local_ships() {
        let live = std::env::var("DOGLEG_LIVE").expect("the LIVE folder");
        let path = std::env::temp_dir().join(format!("dogleg-ships-{}.json", rand::random::<u64>()));
        fs::copy(".local/inventory-live.json", &path).unwrap();
        let stock = Stock::at(path.to_str().unwrap());
        let found = crate::scan::Scan::open(false).found();
        let show = |when: &str| {
            let view = stock.view(&found);
            let all = owned(&view);
            let sum: i64 = all.iter().map(|o| o["n"].as_i64().unwrap()).sum();
            println!("== {when}: {} moves, {} items, {sum} pieces", stock.book.lock().unwrap().moves.len(), all.len());
            for s in view["ships"].as_array().unwrap() {
                println!("{} {} near {} newer {} cargo {}", s["id"], s["name"], s["near"], s["newer"], s["cargo"]);
                s["items"].as_array().unwrap().iter().for_each(|i| println!("   {} x{}", i["name"], i["n"]));
            }
        };
        let sums = || {
            let mut all: BTreeMap<(String, String), i64> = BTreeMap::new();
            for m in stock.book.lock().unwrap().moves.values().filter(|m| station(&m.place)) {
                *all.entry((m.place.clone(), m.class.clone())).or_default() += m.n;
            }
            all.retain(|_, n| *n != 0);
            all
        };
        let was = sums();
        show("before");
        stock.live(&Path::new(&live).join("Game.log"));
        stock.backups(&Path::new(&live).join("logbackups"));
        show("after");
        println!("{:?}", stock.book.lock().unwrap().handed);
        let now = sums();
        now.iter().filter(|(k, n)| was.get(k) != Some(n)).for_each(|(k, n)| println!("station {k:?} {:?} to {n}", was.get(k)));
        was.keys().filter(|k| !now.contains_key(k)).for_each(|k| println!("station {k:?} gone"));
        let _ = fs::remove_file(path);
    }
    #[test]
    #[ignore = "Reads this PC's own logs into a copy of its list"]
    fn local_wikelo() {
        let live = std::env::var("DOGLEG_LIVE").expect("the LIVE folder");
        let path = std::env::temp_dir().join(format!("dogleg-trades-{}.json", rand::random::<u64>()));
        fs::copy(".local/inventory-live.json", &path).unwrap();
        let stock = Stock::at(path.to_str().unwrap());
        let found = crate::scan::Scan::open(false).found();
        let all = |when: &str| -> BTreeMap<(String, String), (i64, bool)> {
            let view = stock.view(&found);
            let all = owned(&view);
            println!("== {when}: {} items, {} pieces", all.len(), all.iter().map(|o| o["n"].as_i64().unwrap()).sum::<i64>());
            let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
            all.iter().map(|o| ((text(&o["name"]), text(&o["place"])), (o["n"].as_i64().unwrap(), o["at"] == 0))).collect()
        };
        let before = all("before");
        for _ in 0..2 {
            stock.live(&Path::new(&live).join("Game.log"));
            stock.backups(&Path::new(&live).join("logbackups"));
            let after = all("read");
            for (k, (n, _)) in &after {
                let was = before.get(k).map_or(0, |b| b.0);
                if was != *n {
                    println!("{} at {}: {was} to {n}", k.0, k.1);
                }
            }
            before.keys().filter(|k| !after.contains_key(k)).for_each(|k| println!("{k:?} gone"));
        }
        for m in stock.book.lock().unwrap().moves.values().filter(|m| m.class.starts_with('=')) {
            println!("{} {} {} at {}", m.at, m.n, m.class, m.place);
        }
        // For a look at the pages, in the folder with the copy.
        let mut view = stock.view(&found);
        view["control"] = true.into();
        fs::write("inventory.json", view.to_string()).unwrap();
        fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "Rehearses a hotfix on a copy of this PC's own list, scan and logs"]
    fn local_hotfix() {
        let live = std::env::var("DOGLEG_LIVE").expect("the LIVE folder");
        let dir = std::env::temp_dir().join(format!("dogleg-hotfix-{}", rand::random::<u64>()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("inventory-live.json");
        fs::copy(".local/inventory-live.json", &path).unwrap();
        let stock = Stock::at(path.to_str().unwrap());
        let found = crate::scan::Scan::open(false).found();
        let counts = |view: &Value| {
            let all = owned(view);
            (all.len(), all.iter().map(|o| o["n"].as_i64().unwrap()).sum::<i64>())
        };
        println!("before {:?}", counts(&stock.view(&found)));
        stock.live(&Path::new(&live).join("Game.log"));
        stock.backups(&Path::new(&live).join("logbackups"));
        let view = stock.view(&found);
        println!("logs read again {:?}, asks {}", counts(&view), view["patch"]);
        let log = dir.join("Game.log");
        let at = "2026-12-24T03:00:00";
        fs::write(&log, format!("<{at}.000Z> FileVersion: 5.0.205.51942\n<{at}.001Z> Branch: sc-alpha-5.0.0\n{}\n", " ".repeat(200))).unwrap();
        stock.live(&log);
        let view = stock.view(&found);
        println!("new build {:?}, asks {}", counts(&view), view["patch"]);
        for (to, wipe) in [(Some("3723364946"), false), (None, true), (Some("3723364946"), true)] {
            let was = stock.book.lock().unwrap().clone();
            assert!(stock.settle(to, wipe, &found).unwrap());
            println!("moved {to:?} wiped {wipe}: {:?}", counts(&stock.view(&found)));
            *stock.book.lock().unwrap() = was;
        }
        println!("{:?}", fs::read_dir(&dir).unwrap().flatten().map(|f| f.file_name()).collect::<Vec<_>>());
        let _ = fs::remove_dir_all(dir);
    }
    #[test]
    #[ignore = "Reads this PC's own game logs"]
    fn local_logs() {
        let live = std::env::var("DOGLEG_LIVE").expect("the LIVE folder");
        let path = std::env::temp_dir().join(format!("dogleg-inventory-{}.json", rand::random::<u64>()));
        let stock = Stock::at(path.to_str().unwrap());
        let clock = std::time::Instant::now();
        stock.backups(&Path::new(&live).join("logbackups"));
        stock.live(&Path::new(&live).join("Game.log"));
        println!("read in {:?}, file {} bytes", clock.elapsed(), fs::metadata(&path).unwrap().len());
        let clock = std::time::Instant::now();
        let view = stock.view(&[]);
        println!("view in {:?}, {} bytes", clock.elapsed(), view.to_string().len());
        println!("{}", serde_json::to_string_pretty(&view["places"]).unwrap());
        let items = view["items"].as_array().unwrap();
        println!("{}", serde_json::to_string_pretty(&view["supplies"]["patches"]).unwrap());
        for i in view["supplies"]["items"].as_array().unwrap().iter().take(25) {
            println!("{} | {} | {} | rate {} | {}", i["name"], i["kind"], i["all"], i["rate"], i["by"]);
        }
        println!("{}", serde_json::to_string_pretty(&view["boxes"]).unwrap());
        for s in view["ships"].as_array().unwrap() {
            println!("SHIP {s}");
        }
        for i in items.iter().filter(|i| i["place"].as_str().unwrap().starts_with(BOX)) {
            println!("BOX {} | {} | {}", i["place"], i["name"], i["count"]);
        }
        println!("{} rows, {} moves", items.len(), stock.book.lock().unwrap().moves.len());
        for i in items.iter().take(60) {
            println!("{} | {} | {} | +{} -{}", view["places"][i["place"].as_str().unwrap()], i["name"], i["item"], i["in"], i["out"]);
        }
        let _ = fs::remove_file(path);
    }
}
