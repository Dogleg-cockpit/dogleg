//! Jobs: one run of mining or salvage, followed from the work to the last sale
//! over any number of play sessions. The game log gives finished refinery orders,
//! raw ore sold to a refinery (without the amount) and every commodity sale. It
//! says nothing when an order is placed: the fee the player names marks it. So
//! which job a sale belongs to is a match the player can change. Costs the player
//! or the ship explained are here too.
use crate::earnings::{Event, Kind};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod stock;
pub use stock::{Lot, To};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// How far back the first start reads the game's old logs.
const REACH: i64 = 3 * DAY;
/// Time in the work mode before it counts as a new job.
const WARM: i64 = MINUTE;
/// Sales this close together are one trip to the terminal.
const TRIP: i64 = 2 * HOUR;
/// A job with no sale for this long looks finished.
const QUIET: i64 = 30 * MINUTE;
/// A refused sale is answered within this time.
const REFUSED: i64 = 15_000;
/// Jobs, payouts and costs are kept equally long, or no ship's sum would hold.
const KEEP: i64 = 365 * DAY;
const MOST: usize = 400;
const MOST_ROWS: usize = 1000;
const MOST_FLIGHTS: usize = 2000;
/// Runs that count for what one gives.
const YIELDS: usize = 10;
/// The balance pays an insurance claim within this time. On LIVE it took a second.
const PAID: i64 = 10_000;
/// The ship boarded this soon after a claim is the one that was claimed.
const BOARD: i64 = 10 * MINUTE;
/// A salvage claim bought this long before the work belongs to that work.
const AHEAD: i64 = 12 * HOUR;
/// The first wreck can fall before the job is noted.
const EARLY: i64 = 5 * MINUTE;
/// A sale this long after the ship landed is still of its load. Players log out
/// between the landing and the terminal.
const UNLOAD: i64 = 3 * DAY;
/// Time playing between two hauls that are one: the way back and loading again.
const AGAIN: i64 = 2 * HOUR;
/// Refuels and repairs count for a haul this long before and after it.
const BEFORE: i64 = HOUR;
const AFTER: i64 = 30 * MINUTE;
/// More sales of one run, when no order says what is left of it.
const LATER: i64 = 14 * DAY;
/// Longest step between two frames that still counts as work.
const BEAT: i64 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Work {
    Mining,
    Salvage,
}
impl Work {
    /// The seat modes of the telemetry SDK.
    pub fn of(operator: Option<i64>) -> Option<Self> {
        match operator {
            Some(7) => Some(Self::Mining),
            Some(11) => Some(Self::Salvage),
            _ => None,
        }
    }
}
/// What the first version took for a refinery order was raw ore sold there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Order {
    id: u64,
    at: i64,
    place: String,
    fee: Option<i64>,
    ready: Option<i64>,
}
pub const INSURANCE: &str = "Insurance";
pub const RIGHTS: &str = "Salvage claim";
/// The player's answer to a cost there is no better word for.
pub const ELSE: &str = "Something else";
/// Finished orders at one refinery, as last announced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Notice {
    at: i64,
    place: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Use {
    /// Fuel, repair, rearm or an insurance claim.
    Service,
    Refinery,
    Other,
}
/// A balance drop the log does not explain, and what it was for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spend {
    /// The moment of the drop, which is also its name.
    pub at: i64,
    pub amount: i64,
    #[serde(rename = "for")]
    pub used: Use,
    pub what: String,
    pub ship: String,
    pub class: String,
    pub job: Option<u64>,
    /// Worked out from the ship, not said by the player.
    pub guess: bool,
}
/// The ship behind some money. A blank class is the player's word that none was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Craft {
    pub class: String,
    pub ship: String,
}
/// Money with a ship behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub craft: Craft,
    pub at: i64,
    pub amount: i64,
    pub cost: bool,
    pub group: String,
    pub label: String,
}
/// Guns, missiles and components bought for a ship. One purchase can be split
/// between several. A blank class is a spare, or the player's word that it was
/// for none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// When the log told of the purchase, which is also its name.
    pub at: i64,
    pub n: i64,
    pub amount: i64,
    pub label: String,
    pub class: String,
    pub ship: String,
}
pub const PARTS: &str = "Weapons and parts";
/// A contract payout or a cargo sale. It goes to the ship flown last before it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Take {
    id: u64,
    pub at: i64,
    pub amount: i64,
    pub group: String,
    pub label: String,
    pub ship: Option<Craft>,
    /// The player picked the ship.
    #[serde(default)]
    picked: bool,
}
/// An insurance claim. The log gives the time and an id that stays with the
/// ship, but neither its name nor the price.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Claim {
    pub at: i64,
    id: String,
    pub ship: Option<Craft>,
    /// Its cost was looked for once. After that the player decides.
    done: bool,
}
/// A salvage contract taken on. A bought claim is paid at that moment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Right {
    at: i64,
    title: String,
    /// Its price was looked for once.
    done: bool,
}
/// A wreck the player broke up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Wreck {
    at: i64,
    class: String,
}
/// One material a refinery order gives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Good {
    pub name: String,
    pub quality: Option<u32>,
    /// In hundredths of an SCU.
    pub amount: u64,
}
impl Good {
    /// The same line, though its quality did not read on one of the looks.
    fn same(&self, other: &Good) -> bool {
        let quality = self.quality.is_none() || other.quality.is_none() || self.quality == other.quality;
        self.name == other.name && self.amount == other.amount && quality
    }
}
/// A refinery order, as its screen showed it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub place: String,
    pub goods: Vec<Good>,
    pub due: i64,
    /// When it began, worked out, and how far off that can be.
    pub start: Option<i64>,
    pub slack: i64,
    pub seen: i64,
    /// Every line of its list was seen.
    pub whole: bool,
    /// The payment for it, which knows its job.
    pub fee: Option<i64>,
    #[serde(default)]
    pub id: u64,
    /// The goods left the refinery. Where they are now is in the lots.
    #[serde(default)]
    pub picked: bool,
    /// The run, as the player said it. The payment tells too, once it is known.
    #[serde(default)]
    pub job: Option<u64>,
    /// Entered by the player, not read.
    #[serde(default)]
    pub typed: bool,
}
/// One flight in the pilot's seat, from the takeoff to the landing. The times
/// also come from a clock that runs only while the player is in the game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Flight {
    craft: Craft,
    start: i64,
    end: i64,
    began: i64,
    ended: i64,
    from: String,
    to: String,
}
/// Refined goods on their way to a buyer.
struct Haul {
    flights: Vec<Flight>,
    start: i64,
    end: i64,
    /// The playing clock from loading or the takeoff to the last sale.
    began: i64,
    ended: i64,
    /// Runs on board of which nothing is sold yet.
    waits: Vec<u64>,
}
/// The same place, though the log and the telemetry write it a little otherwise.
fn at_place(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let (a, b) = (plain(a), plain(b));
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Sale {
    id: u64,
    at: i64,
    label: String,
    /// Zero while unknown: the log gives none for raw ore.
    amount: i64,
    /// Whole SCU as the terminal counts them. A part of one counts as one.
    scu: i64,
    place: String,
    /// The balance rose by this amount at that moment.
    paid: bool,
    /// Sold to the refinery as mined.
    #[serde(default)]
    raw: bool,
    /// The time of the balance change that paid it, which pays nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row: Option<i64>,
    /// What the terminal paid, when only a part of it was from this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    of: Option<i64>,
    /// The playing clock at the sale, when Dogleg saw it live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clock: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Job {
    id: u64,
    work: Work,
    start: i64,
    worked: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    orders: Vec<Order>,
    #[serde(default)]
    ready: Vec<Notice>,
    sales: Vec<Sale>,
    /// When the player closed it.
    done: Option<i64>,
    /// The ship that did the work.
    #[serde(default)]
    ship: Option<Craft>,
    /// When that ship last landed after the work, before an order was paid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    landed: Option<i64>,
    /// What was not sold stays with the player.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    kept: bool,
    /// When the player began to load the refined goods, also by the playing clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hauling: Option<(i64, i64)>,
    /// The player opened it again, so it does not close by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    reopened: bool,
}
/// When the last refinery order of a job was paid.
fn ordered(spent: &[Spend], job: u64) -> Option<i64> {
    let fees = spent.iter().filter(|s| s.job == Some(job) && s.used == Use::Refinery);
    fees.map(|s| s.at).max()
}
impl Job {
    fn fresh(&self) -> bool {
        self.ready.is_empty() && self.sales.is_empty()
    }
    /// Its goods are still in the ship, as far as anyone knows.
    fn out(&self, spent: &[Spend]) -> bool {
        self.done.is_none() && self.fresh() && ordered(spent, self.id).is_none()
    }
    /// The last sale of refined goods. Raw ore says nothing about an order.
    fn refined(&self) -> i64 {
        let sales = self.sales.iter().filter(|s| !s.raw);
        sales.map(|s| s.at).max().unwrap_or(0)
    }
    fn sold(&self) -> i64 {
        self.sales.iter().map(|s| s.at).max().unwrap_or(0)
    }
    /// SCU hundredths sold of one material.
    fn gone(&self, name: &str) -> i64 {
        self.sales.iter().filter(|s| !s.raw && s.label.eq_ignore_ascii_case(name)).map(|s| s.scu * 100).sum()
    }
    /// What its orders gave and is not sold, by material. A terminal counts a
    /// part of an SCU as a whole one, so less than one after a sale is nothing.
    fn left(&self, batches: &[&Batch]) -> Vec<(String, i64)> {
        let mut all: Vec<(String, i64)> = vec![];
        for g in batches.iter().flat_map(|b| &b.goods) {
            match all.iter_mut().find(|(name, _)| *name == g.name) {
                Some((_, n)) => *n += g.amount as i64,
                None => all.push((g.name.clone(), g.amount as i64)),
            }
        }
        for (name, n) in &mut all {
            *n -= self.gone(name);
        }
        all.retain(|(name, n)| *n >= 100 || *n > 0 && self.gone(name) == 0);
        all
    }
    /// Every order it paid for was read completely, so it holds nothing else.
    fn whole(&self, spent: &[Spend], batches: &[&Batch]) -> bool {
        let paid = spent.iter().filter(|s| s.job == Some(self.id) && s.used == Use::Refinery).count();
        paid > 0 && paid == batches.len() && batches.iter().all(|b| b.whole)
    }
    fn view(&self, at: i64, spent: &[Spend], wrecks: &[&Wreck], batches: &[&Batch], stored: bool) -> Value {
        let left = self.left(batches);
        let paid = |used: Use| spent.iter().filter(move |s| s.job == Some(self.id) && s.used == used);
        let told = self.ready.iter().map(|n| n.at).max().unwrap_or(0).max(self.refined());
        // Every order it paid for was read and collected.
        let picked = !batches.is_empty() && batches.iter().all(|b| b.picked) && paid(Use::Refinery).count() <= batches.len();
        let stage = if self.done.is_some() {
            "done"
        } else if self.hauling.is_some_and(|(at, _)| at > self.refined()) {
            "hauling"
        } else if picked && stored && self.refined() == 0 {
            "stored"
        } else if !picked
            && (self.ready.iter().any(|n| n.at > self.refined())
                || batches.iter().any(|b| !b.picked && b.due <= at && b.due > self.refined()))
        {
            "collect"
        } else if !picked && ordered(spent, self.id).is_some_and(|o| o > told) {
            "refining"
        } else if self.fresh() {
            "working"
        } else if self.whole(spent, batches) && left.iter().any(|(_, n)| *n >= 100) {
            // Sold in parts, at other places or on other days.
            "selling"
        } else if at - self.sold() > QUIET {
            "confirm"
        } else {
            "selling"
        };
        json!({"id":self.id,"work":self.work,"start":self.start,"worked":self.worked,
            "ready":self.ready,"sales":self.sales,"done":self.done,"stage":stage,"ship":self.ship,
            "batches":batches,"landed":self.landed,"kept":self.kept,"wrecks":wrecks,
            "left":left.iter().map(|(name, n)| json!({"name":name,"amount":n})).collect::<Vec<_>>(),
            "orders":paid(Use::Refinery).map(|s|json!({"at":s.at,"amount":s.amount})).collect::<Vec<_>>(),
            "claims":paid(Use::Other).map(|s|json!({"at":s.at,"amount":s.amount})).collect::<Vec<_>>(),
            "earned":self.sales.iter().map(|s|s.amount).sum::<i64>(),
            "fees":spent.iter().filter(|s|s.job==Some(self.id)).map(|s|s.amount).sum::<i64>()})
    }
}
#[derive(Default, Serialize, Deserialize)]
pub struct Book {
    jobs: Vec<Job>,
    #[serde(default)]
    pub spent: Vec<Spend>,
    #[serde(default)]
    pub takes: Vec<Take>,
    /// The ship flown last.
    #[serde(default)]
    pub flown: Option<Craft>,
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    claims: Vec<Claim>,
    #[serde(default)]
    rights: Vec<Right>,
    #[serde(default)]
    wrecks: Vec<Wreck>,
    #[serde(default)]
    batches: Vec<Batch>,
    #[serde(default)]
    lots: Vec<Lot>,
    /// Goods had no place at first.
    #[serde(default)]
    stowed: bool,
    #[serde(default)]
    flights: Vec<Flight>,
    /// Time in the game so far.
    #[serde(default)]
    clock: i64,
    /// Salvage claims and wrecks were not kept at first.
    #[serde(default)]
    salvage: bool,
    /// Costs whose answer was taken back. They are asked again at any age.
    #[serde(default)]
    pub again: Vec<i64>,
    next: u64,
    /// Everything the log said up to this moment is in the book.
    seen: i64,
    /// What it said at exactly that moment.
    edge: Vec<Event>,
    /// The player's last step, and the goods before the latest sales.
    #[serde(skip)]
    undo: Option<stock::Before>,
    #[serde(skip)]
    sold: Vec<stock::Before>,
    #[serde(skip)]
    beat: Option<(Work, i64)>,
    #[serde(skip)]
    warm: i64,
    /// The ship in the pilot's seat once it was seen in the air, with the time
    /// and the place it took off from.
    #[serde(skip)]
    aloft: Option<(String, i64, i64, String)>,
    /// The latest frame of the game.
    #[serde(skip)]
    frame: i64,
    #[serde(skip)]
    pub dirty: bool,
}
impl Claim {
    fn paid(&self, at: i64) -> bool {
        (self.at - 1000..=self.at + PAID).contains(&at)
    }
}
impl Book {
    /// Turn the orders of the first version into what they were.
    pub fn upgrade(&mut self) -> bool {
        let mut found = false;
        for n in 0..self.jobs.len() {
            for o in std::mem::take(&mut self.jobs[n].orders) {
                found = true;
                let j = &mut self.jobs[n];
                if let Some(at) = o.ready {
                    j.ready.retain(|n| n.place != o.place);
                    j.ready.push(Notice {
                        at,
                        place: o.place.clone(),
                    });
                }
                j.sales.push(Sale {
                    id: o.id,
                    at: o.at,
                    label: "Raw ore".into(),
                    amount: 0,
                    scu: 0,
                    place: o.place,
                    paid: false,
                    raw: true,
                    row: None,
                    of: None,
                    clock: None,
                });
                j.sales.sort_by_key(|s| s.at);
                let id = j.id;
                if let Some(fee) = o.fee.filter(|f| *f > 0) {
                    self.spent.push(Spend {
                        at: o.at,
                        amount: fee,
                        used: Use::Refinery,
                        what: "Refinery fee".into(),
                        ship: String::new(),
                        class: String::new(),
                        job: Some(id),
                        guess: false,
                    });
                }
            }
        }
        // It also opened a job for each of them. Those go back to the run before.
        let mut n = 1;
        while found && n < self.jobs.len() {
            let j = &self.jobs[n];
            let only = j.worked == 0
                && j.done.is_none()
                && j.ready.is_empty()
                && j.sales.iter().all(|s| s.raw);
            let before = &self.jobs[n - 1];
            if only && j.work == before.work && before.done.is_none() {
                let mut sales = self.jobs.remove(n).sales;
                self.jobs[n - 1].sales.append(&mut sales);
            } else {
                n += 1;
            }
        }
        self.dirty |= found;
        found
    }
    pub fn spend(&mut self, s: Spend) {
        self.spent.retain(|x| x.at != s.at && s.at - x.at <= KEEP);
        self.again.retain(|at| *at != s.at);
        // The player's word on a claimed ship also holds for its next claim.
        if s.what == INSURANCE && !s.guess {
            let craft = Craft { class: s.class.clone(), ship: s.ship.clone() };
            if let Some(n) = self.claims.iter().position(|c| c.paid(s.at)) {
                let id = self.claims[n].id.clone();
                self.claims[n].ship = Some(craft.clone());
                for c in self.claims.iter_mut().filter(|c| c.id == id && c.ship.is_none()) {
                    c.ship = Some(craft.clone());
                }
            }
        }
        self.spent.push(s);
        self.spent.sort_by_key(|s| s.at);
        self.pair();
        self.dirty = true;
    }
    /// More that a cost worked out in that time paid for. What the player said
    /// stays as it is, and two such costs say nothing.
    pub fn also(&mut self, class: &str, time: std::ops::RangeInclusive<i64>, what: &[&str]) {
        let mut fit = self.spent.iter_mut().filter(|s| {
            s.used == Use::Service && s.class == class && time.contains(&s.at)
        });
        let (Some(s), None) = (fit.next(), fit.next()) else {
            return;
        };
        for w in what {
            if s.guess && !s.what.split(", ").any(|had| had == *w) {
                s.what = format!("{}, {w}", s.what);
                self.dirty = true;
            }
        }
    }
    pub fn part(&mut self, at: i64, parts: Vec<Part>) {
        self.parts.retain(|p| p.at != at && at - p.at <= KEEP);
        self.parts.extend(parts);
        self.parts.sort_by_key(|p| p.at);
        self.dirty = true;
    }
    /// The insurance claim that a balance drop at this moment paid for.
    pub fn claim(&self, at: i64) -> Option<&Claim> {
        self.claims.iter().find(|c| c.paid(at))
    }
    /// Claims with a known ship whose cost was not looked for yet.
    pub fn claimed(&self) -> Vec<(i64, Craft)> {
        let open = self.claims.iter().filter(|c| !c.done);
        open.filter_map(|c| Some((c.at, c.ship.clone()?))).collect()
    }
    /// The ship behind a claim, by the log. It settles a claim with no ship
    /// and one that was guessed from the ship boarded next. The player's own
    /// word stays.
    pub fn name_claim(&mut self, at: i64, craft: &Craft) {
        let Some(n) = self.claims.iter().position(|c| c.at == at) else { return };
        let claim = &self.claims[n];
        let costs: Vec<usize> = (0..self.spent.len()).filter(|i| self.spent[*i].what == INSURANCE && claim.paid(self.spent[*i].at)).collect();
        let same = |c: &Craft| c.class.eq_ignore_ascii_case(&craft.class);
        if claim.ship.as_ref().is_some_and(same) || costs.iter().any(|i| !self.spent[*i].guess) {
            return;
        }
        self.claims[n].ship = Some(craft.clone());
        for i in costs {
            let s = &mut self.spent[i];
            (s.class, s.ship) = (craft.class.clone(), craft.ship.clone());
        }
        self.dirty = true;
    }
    pub fn close_claim(&mut self, at: i64) {
        for c in self.claims.iter_mut().filter(|c| c.at == at) {
            c.done = true;
            self.dirty = true;
        }
    }
    fn insure(&mut self, e: &Event) {
        if self.claims.iter().any(|c| c.at == e.at && c.id == e.label) {
            return;
        }
        let same = self.claims.iter().filter(|c| c.id == e.label && c.ship.is_some());
        let ship = same.max_by_key(|c| c.at).and_then(|c| c.ship.clone());
        self.claims.retain(|c| e.at - c.at <= KEEP);
        self.claims.push(Claim {
            at: e.at,
            id: e.label.clone(),
            ship,
            done: false,
        });
        self.claims.sort_by_key(|c| c.at);
        self.dirty = true;
    }
    /// The ship in the pilot's seat now.
    pub fn fly(&mut self, class: &str, ship: &str, at: i64) {
        // Two claims before boarding do not say which one this is.
        let recent = |c: &&mut Claim| (c.at..=c.at + BOARD).contains(&at);
        let taken = self.claims.iter_mut().filter(recent).any(|c| c.ship.as_ref().is_some_and(|s| s.class == class));
        let mut open = self.claims.iter_mut().filter(recent).filter(|c| c.ship.is_none());
        if let (false, Some(c), None) = (taken, open.next(), open.next()) {
            c.ship = Some(Craft { class: class.into(), ship: ship.into() });
            self.dirty = true;
        }
        if self.flown.as_ref().is_none_or(|c| c.class != class) {
            self.flown = Some(Craft {
                class: class.into(),
                ship: ship.into(),
            });
            self.dirty = true;
        }
    }
    /// Payouts in order, each kept once. Two alike at one moment are two.
    pub fn pay(&mut self, list: Vec<(i64, i64, &str, String, Option<Craft>)>) {
        for (n, (at, amount, group, label, ship)) in list.iter().enumerate() {
            let twin = |a: i64, m: i64, l: &str| a == *at && m == *amount && l == label;
            let nth = list[..n].iter().filter(|t| twin(t.0, t.1, &t.3)).count();
            if self.takes.iter().filter(|t| twin(t.at, t.amount, &t.label)).count() > nth {
                continue;
            }
            let id = self.id();
            self.takes.retain(|t| at - t.at <= KEEP);
            self.takes.push(Take {
                id,
                at: *at,
                amount: *amount,
                group: (*group).into(),
                label: label.clone(),
                ship: ship.clone(),
                picked: false,
            });
            self.dirty = true;
        }
    }
    /// The ship of a job or a payout, as the player says it.
    /// Every ship that earned or cost something, as name and class.
    pub fn ships(&self) -> Vec<(String, String)> {
        let jobs = self.jobs.iter().filter_map(|j| j.ship.as_ref());
        let takes = self.takes.iter().filter_map(|t| t.ship.as_ref());
        jobs.chain(takes)
            .filter(|c| !c.class.is_empty())
            .map(|c| (c.ship.clone(), c.class.clone()))
            .chain(
                self.spent
                    .iter()
                    .filter(|s| !s.class.is_empty())
                    .map(|s| (s.ship.clone(), s.class.clone())),
            )
            .collect()
    }
    pub fn assign(&mut self, job: Option<u64>, take: Option<u64>, craft: Craft) -> bool {
        let slot = if let Some(id) = job {
            self.jobs.iter_mut().find(|j| j.id == id).map(|j| &mut j.ship)
        } else {
            self.takes.iter_mut().find(|t| Some(t.id) == take).map(|t| {
                t.picked = true;
                &mut t.ship
            })
        };
        let Some(slot) = slot else { return false };
        *slot = Some(craft);
        self.dirty = true;
        true
    }
    /// Jobs from before the ship was noted, by a flight during the work.
    pub fn recall(&mut self, flown: impl Fn(i64) -> Option<Craft>) {
        for j in self.jobs.iter_mut().filter(|j| j.ship.is_none() && j.worked > 0) {
            j.ship = flown(j.start + WARM);
            self.dirty |= j.ship.is_some();
        }
    }
    /// Forget what a drop was for.
    pub fn unspend(&mut self, at: i64) -> bool {
        let before = self.spent.len();
        self.spent.retain(|s| s.at != at);
        let found = self.spent.len() != before;
        if found {
            self.again.push(at);
            self.dirty = true;
        }
        found
    }
    /// Whether a refinery fee can go to this job.
    pub fn has(&self, id: u64) -> bool {
        self.jobs.iter().any(|j| j.id == id)
    }
    /// Salvage contracts whose price was not looked for yet.
    pub fn rights(&self) -> Vec<i64> {
        self.rights.iter().filter(|r| !r.done).map(|r| r.at).collect()
    }
    /// The price of a salvage claim, or none: a contract can also be free.
    pub fn close_right(&mut self, at: i64, cost: Option<(i64, i64)>) {
        for r in self.rights.iter_mut().filter(|r| r.at == at) {
            r.done = true;
        }
        self.dirty = true;
        if let Some((at, amount)) = cost {
            self.spend(Spend {
                at,
                amount,
                used: Use::Other,
                what: RIGHTS.into(),
                ship: String::new(),
                class: String::new(),
                job: None,
                guess: true,
            });
            self.adopt();
        }
    }
    /// Give each salvage claim to the run it was bought for: the one still out,
    /// or the next one.
    fn adopt(&mut self) {
        for n in 0..self.spent.len() {
            let s = &self.spent[n];
            if s.job.is_some() || s.used != Use::Other || s.what != RIGHTS {
                continue;
            }
            let runs = || self.jobs.iter().filter(|j| j.work == Work::Salvage && j.worked > 0);
            let ends = |j: &Job| {
                let sold = j.sales.iter().map(|s| s.at).min();
                let order = self.spent.iter().filter(|s| s.job == Some(j.id) && s.used == Use::Refinery);
                sold.into_iter().chain(order.map(|s| s.at)).chain(j.done).min().unwrap_or(i64::MAX)
            };
            let now = runs().filter(|j| j.start <= s.at && s.at < ends(j)).max_by_key(|j| j.start);
            let next = runs().filter(|j| (s.at..=s.at + AHEAD).contains(&j.start)).min_by_key(|j| j.start);
            if let Some(id) = now.or(next).map(|j| j.id) {
                self.spent[n].job = Some(id);
                self.dirty = true;
            }
        }
    }
    /// The ship in the pilot's seat touched down, or took off.
    pub fn land(&mut self, class: &str, landed: Option<bool>, place: &str, at: i64) {
        match landed {
            Some(false) if self.aloft.as_ref().is_none_or(|a| a.0 != class) => {
                self.aloft = Some((class.into(), at, self.clock, place.into()));
            }
            Some(true) => {
                let Some((_, start, began, from)) = self.aloft.take().filter(|a| a.0 == class) else {
                    return;
                };
                let ship = self.flown.as_ref().filter(|c| c.class == class).map_or(class, |c| &c.ship).to_owned();
                let craft = Craft { class: class.into(), ship };
                self.flights.push(Flight { craft, start, end: at, began, ended: self.clock, from, to: place.into() });
                self.flights.retain(|f| at - f.end <= KEEP);
                let more = self.flights.len().saturating_sub(MOST_FLIGHTS);
                self.flights.drain(..more);
                self.dirty = true;
                let ship = |j: &Job| j.worked > 0 && j.ship.as_ref().is_some_and(|s| s.class == class);
                let n = self.jobs.iter().rposition(|j| ship(j) && j.start <= at && j.out(&self.spent));
                if let Some(n) = n {
                    self.jobs[n].landed = Some(at);
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }
    /// One frame of the game. The clock runs only while the player is in it.
    pub fn tick(&mut self, playing: bool, at: i64) {
        if !playing {
            return;
        }
        let gap = at - std::mem::replace(&mut self.frame, at);
        if (0..=BEAT).contains(&gap) {
            self.clock += gap;
        }
    }
    /// The flights that took refined goods to where they were sold, in whatever
    /// ship. One load can hold several runs and be sold in several places.
    /// Goods sold where they were refined were not hauled.
    fn hauls(&self) -> Vec<Haul> {
        let mut all: Vec<Haul> = vec![];
        let marks: Vec<(i64, i64)> = self.jobs.iter().filter_map(|j| j.hauling).collect();
        let mut add = |flights: Vec<Flight>, end: i64, clock: i64, waits: Option<u64>| {
            let (Some(first), Some(last)) = (flights.first(), flights.last()) else { return };
            // Loading counts from when the player said so, for the whole load.
            // Goods loaded days before are only on board.
            let near = |(at, clock): &&(i64, i64)| (first.start - AHEAD..=first.start).contains(at) && first.began - clock <= HOUR;
            let loaded = marks.iter().filter(near).min();
            let (start, began) = loaded.copied().unwrap_or((first.start, first.began));
            let ended = clock.max(last.ended);
            all.push(Haul { start, end, began, ended, flights, waits: waits.into_iter().collect() });
        };
        for job in &self.jobs {
            let sales: Vec<&Sale> = job.sales.iter().filter(|s| !s.raw).collect();
            let waits = job.hauling.filter(|(at, _)| job.done.is_none() && *at > job.refined());
            if sales.is_empty() && waits.is_none() {
                continue;
            }
            let homes = self.homes(job);
            let home = |place: &str| homes.iter().any(|h| at_place(&h.1, place));
            let ready = homes.iter().map(|h| h.0).chain(job.hauling.map(|h| h.0)).min().unwrap_or(i64::MAX);
            for s in sales.into_iter().filter(|s| !home(&s.place)) {
                let mut before = self.flights.iter().filter(|f| f.end <= s.at && f.start >= ready).rev().peekable();
                let Some(craft) = before.peek().filter(|f| s.at - f.end <= UNLOAD).map(|f| f.craft.class.clone()) else {
                    continue;
                };
                let mut way: Vec<Flight> = vec![];
                for f in before.filter(|f| f.craft.class == craft) {
                    way.push(f.clone());
                    if home(&f.from) {
                        break;
                    }
                }
                // Without the takeoff from the refinery only the last flight is sure.
                if !way.last().is_some_and(|f| home(&f.from)) && job.hauling.is_none() {
                    way.truncate(1);
                }
                way.reverse();
                add(way, s.at, s.clock.unwrap_or(0), None);
            }
            // Under way, nothing sold since.
            if let Some((at, _)) = waits {
                let mut way: Vec<Flight> = self.flights.iter().filter(|f| f.start >= at).cloned().collect();
                let first = way.first().map(|f| f.craft.class.clone());
                if let Some(class) = self.aboard(job.id).map(|c| c.class.clone()).or(first) {
                    way.retain(|f| f.craft.class == class);
                }
                let end = way.last().map_or(at, |f| f.end);
                add(way, end, 0, Some(job.id));
            }
        }
        // Sales of one load are one haul, and so is going back for the rest.
        all.sort_by_key(|h| (h.end, h.start));
        let mut one: Vec<Haul> = vec![];
        for mut h in all {
            let near = |o: &&mut Haul| {
                let (last, next) = (o.flights.last().unwrap(), &h.flights[0]);
                next.craft.class == last.craft.class && (next.start <= o.end || next.began - last.ended <= AGAIN)
            };
            let Some(o) = one.last_mut().filter(near) else {
                one.push(h);
                continue;
            };
            let class = o.flights[0].craft.class.clone();
            let from = o.flights[0].start.min(h.flights[0].start);
            let to = o.flights.last().unwrap().end.max(h.flights.last().unwrap().end);
            o.flights = self.flights.iter().filter(|f| f.craft.class == class && f.start >= from && f.end <= to).cloned().collect();
            (o.start, o.end) = (o.start.min(h.start), o.end.max(h.end));
            (o.began, o.ended) = (o.began.min(h.began), o.ended.max(h.ended));
            o.waits.append(&mut h.waits);
        }
        one
    }
    /// Where the refined goods of a run came from, and since when.
    fn homes(&self, job: &Job) -> Vec<(i64, String)> {
        let batches = self.of(job.id).into_iter().map(|b| (b.due, b.place.clone()));
        batches.chain(job.ready.iter().map(|n| (n.at, n.place.clone()))).collect()
    }
    /// The hauls of a run as the page shows them. The runs of one load share
    /// its time and costs by what each of them earned, or before that by what
    /// each has to sell.
    fn hauled(&self, job: &Job, hauls: &[Haul]) -> Value {
        let (mut time, mut cost, mut flights, mut ships, mut stops) = (0., 0., 0, vec![], vec![]);
        for h in hauls {
            let sold = |j: &Job| -> i64 {
                let within = |s: &&Sale| !s.raw && (h.start..=h.end).contains(&s.at);
                let sales: Vec<&Sale> = j.sales.iter().filter(within).collect();
                if sales.is_empty() {
                    return 0;
                }
                let homes = self.homes(j);
                // A sale of what nobody knows the refinery of still had its part.
                let away = sales.iter().filter(|s| !homes.iter().any(|p| at_place(&p.1, &s.place)));
                away.map(|s| s.amount).sum()
            };
            let waiting = |j: &Job| -> i64 {
                let own = h.waits.contains(&j.id);
                if own { self.left(j).iter().map(|g| g.1).sum::<i64>().max(1) } else { 0 }
            };
            let of: &dyn Fn(&Job) -> i64 = if self.jobs.iter().any(|j| sold(j) > 0) { &sold } else { &waiting };
            let all: i64 = self.jobs.iter().map(of).sum();
            if of(job) == 0 {
                continue;
            }
            let share = of(job) as f64 / all as f64;
            let class = &h.flights[0].craft.class;
            let time_of = h.start - BEFORE..=h.end + AFTER;
            let paid = self.spent.iter().filter(|s| s.used == Use::Service && s.class == *class && time_of.contains(&s.at));
            time += (h.ended - h.began).max(0) as f64 * share;
            cost += paid.map(|s| s.amount).sum::<i64>() as f64 * share;
            flights += h.flights.len();
            for f in &h.flights {
                if !ships.contains(&f.craft.ship) {
                    ships.push(f.craft.ship.clone());
                }
                for p in [&f.from, &f.to] {
                    if !p.is_empty() && stops.last() != Some(p) {
                        stops.push(p.clone());
                    }
                }
            }
        }
        if flights == 0 {
            return Value::Null;
        }
        json!({"ships":ships,"stops":stops,"flights":flights,"time":time.round() as i64,"cost":cost.round() as i64})
    }
    fn left(&self, job: &Job) -> Vec<(String, i64)> {
        job.left(&self.of(job.id))
    }
    /// Close runs that sold all their orders gave. The player is only asked
    /// about those with something nobody could read.
    pub fn sweep(&mut self, at: i64) {
        let over = |j: &Job| {
            let batches = self.of(j.id);
            j.done.is_none()
                && !j.reopened
                && j.refined() > 0
                && at - j.sold() > QUIET
                && j.whole(&self.spent, &batches)
                && batches.iter().all(|b| b.due <= at)
                && j.left(&batches).iter().all(|(_, n)| *n < 100)
                && j.sales.iter().all(|s| s.amount > 0)
        };
        let ids: Vec<u64> = self.jobs.iter().filter(|j| over(j)).map(|j| j.id).collect();
        for j in self.jobs.iter_mut().filter(|j| ids.contains(&j.id)) {
            j.done = Some(j.sold());
            self.dirty = true;
        }
        // Closed as not all sold over what was only rounding.
        let sold = |j: &Job| {
            let batches = self.of(j.id);
            j.done.is_some() && j.kept && j.refined() > 0 && at - j.sold() > QUIET && j.whole(&self.spent, &batches) && j.left(&batches).is_empty()
        };
        let ids: Vec<u64> = self.jobs.iter().filter(|j| sold(j)).map(|j| j.id).collect();
        for j in self.jobs.iter_mut().filter(|j| ids.contains(&j.id)) {
            j.kept = false;
            self.dirty = true;
        }
    }
    /// The run that an order paid at this time was for, when only one can be.
    pub fn unrefined(&self, at: i64) -> Option<u64> {
        let fits = |j: &&Job| j.worked > 0 && j.out(&self.spent) && (j.start..=j.start + REACH).contains(&at);
        let mut runs = self.jobs.iter().filter(fits);
        match (runs.next(), runs.next()) {
            (Some(j), None) => Some(j.id),
            (None, _) => self.visited(at),
            _ => None,
        }
    }
    /// The same order on an earlier look.
    fn known(&self, new: &Batch) -> Option<usize> {
        let shared = |b: &Batch| b.goods.iter().any(|g| new.goods.iter().any(|n| g.same(n)));
        // Its time runs on evenly, but shows only minutes.
        self.batches.iter().position(|b| b.place == new.place && (b.due - new.due).abs() <= 10 * MINUTE && shared(b))
    }
    /// Whether the payment for an order is known.
    pub fn paid(&self, batch: &Batch) -> bool {
        self.known(batch).is_some_and(|n| self.batches[n].fee.is_some())
    }
    /// An order seen at a refinery. A long list comes in several looks.
    pub fn refining(&mut self, new: Batch) {
        if let Some(n) = self.known(&new) {
            let b = &mut self.batches[n];
            let before = b.clone();
            for g in &new.goods {
                match b.goods.iter_mut().find(|o| o.same(g)) {
                    Some(o) => o.quality = o.quality.or(g.quality),
                    None => b.goods.push(g.clone()),
                }
            }
            b.whole |= new.whole;
            b.start = b.start.or(new.start);
            // Only what changed is worth a write.
            if (b.due - new.due).abs() > 2 * MINUTE {
                (b.due, b.seen) = (new.due, new.seen);
            }
            self.dirty |= *b != before;
        } else {
            self.batches.retain(|b| new.seen - b.due <= KEEP);
            // The player may have entered it before it was read.
            let near = |b: &Batch| {
                let sum = |b: &Batch| b.goods.iter().map(|g| g.amount as i64).sum::<i64>();
                let paid = b.fee.zip(new.start).is_none_or(|(fee, start)| (fee - start).abs() <= new.slack + 2 * MINUTE);
                b.typed && !b.picked && paid && (sum(b) - sum(&new)).abs() * 20 <= sum(&new)
            };
            if let Some(b) = self.batches.iter_mut().find(|b| near(b)) {
                *b = Batch { id: b.id, fee: b.fee, job: b.job, ..new };
            } else {
                let id = self.id();
                self.batches.push(Batch { id, ..new });
            }
            self.dirty = true;
        }
        self.pair();
    }
    /// Find the payment of each order: the one made as it began, or else the
    /// only one that can be.
    fn pair(&mut self) {
        for n in 0..self.batches.len() {
            let b = &self.batches[n];
            let is_fee = |s: &&Spend| s.used == Use::Refinery && s.at <= b.seen + MINUTE;
            if b.fee.is_some_and(|at| self.spent.iter().filter(is_fee).any(|s| s.at == at)) {
                continue;
            }
            let free = |s: &&Spend| !self.batches.iter().any(|o| o.fee == Some(s.at));
            let mut open: Vec<i64> = self.spent.iter().filter(is_fee).filter(free).map(|s| s.at).collect();
            let fee = if let Some(start) = b.start {
                let near = open.into_iter().filter(|at| (at - start).abs() <= b.slack + 2 * MINUTE);
                near.min_by_key(|at| (at - start).abs())
            } else {
                open.retain(|at| b.seen - at <= 2 * DAY);
                (open.len() == 1).then(|| open[0])
            };
            if fee != b.fee {
                self.batches[n].fee = fee;
                self.dirty = true;
            }
        }
    }
    fn of(&self, job: u64) -> Vec<&Batch> {
        let mine = |b: &&Batch| match self.spent.iter().find(|s| Some(s.at) == b.fee) {
            Some(s) => s.job == Some(job),
            None => b.job == Some(job),
        };
        self.batches.iter().filter(mine).collect()
    }
    /// Orders of no known run, for a week after they are done.
    pub fn loose(&self, at: i64) -> Vec<&Batch> {
        let has = |b: &Batch| b.job.is_some() || self.spent.iter().any(|s| Some(s.at) == b.fee && s.job.is_some());
        self.batches.iter().filter(|b| at - b.due < 7 * DAY && !has(b)).collect()
    }
    /// The wrecks of each salvage run, by its id.
    fn broken(&self, job: &Job) -> Vec<&Wreck> {
        let run = |at: i64| {
            let runs = self.jobs.iter().filter(|j| j.work == Work::Salvage && j.worked > 0);
            let near = runs.filter(|j| (j.start - EARLY..=j.start + AHEAD).contains(&at));
            near.max_by_key(|j| j.start).map(|j| j.id)
        };
        self.wrecks.iter().filter(|w| run(w.at) == Some(job.id)).collect()
    }
    /// Where the old logs have to be read from.
    pub fn since(&mut self, now: i64) -> i64 {
        if self.seen == 0 {
            self.seen = now - REACH;
        }
        if !std::mem::replace(&mut self.salvage, true) {
            self.dirty = true;
            // A salvage run could not be picked for a refinery fee either.
            for n in 0..self.spent.len() {
                let (at, used, job) = (self.spent[n].at, self.spent[n].used, self.spent[n].job);
                let run = |j: &&Job| j.work == Work::Salvage && j.worked > 0 && j.out(&self.spent);
                let run = self.jobs.iter().filter(run).find(|j| (j.start..=j.start + AHEAD).contains(&at));
                if let (Use::Refinery, None, Some(id)) = (used, job, run.map(|j| j.id)) {
                    self.spent[n].job = Some(id);
                }
            }
            return self.seen.min(now - REACH);
        }
        // Claims were not kept at first. What is in the book is skipped.
        if self.claims.is_empty() {
            return self.seen.min(now - REACH);
        }
        self.seen
    }
    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    fn open(&mut self, work: Work, start: i64) -> usize {
        let id = self.id();
        self.jobs.push(Job {
            id,
            work,
            start,
            worked: 0,
            orders: vec![],
            ready: vec![],
            sales: vec![],
            done: None,
            ship: None,
            landed: None,
            kept: false,
            hauling: None,
            reopened: false,
        });
        let old = |j: &Job| j.done.is_some_and(|d| start - d > KEEP);
        self.jobs.retain(|j| !old(j));
        if self.jobs.len() > MOST {
            // Closed jobs go first.
            let n = self.jobs.iter().position(|j| j.done.is_some()).unwrap_or(0);
            self.jobs.remove(n);
        }
        self.jobs.len() - 1
    }
    /// The seat mode of one telemetry frame.
    pub fn beat(&mut self, work: Option<Work>, at: i64) {
        let Some(work) = work else {
            self.beat = None;
            return;
        };
        let gap = match self.beat.replace((work, at)) {
            Some((same, last)) if same == work && (0..=BEAT).contains(&(at - last)) => at - last,
            Some((same, _)) if same == work => 0,
            _ => {
                // A glance at the mode is no work. Time starts over.
                self.warm = 0;
                0
            }
        };
        if gap == 0 {
            return;
        }
        let latest = self.jobs.iter().rposition(|j| j.work == work && j.done.is_none());
        // After an order was paid, more work is a new run.
        let n = if let Some(n) = latest.filter(|n| self.jobs[*n].out(&self.spent)) {
            self.jobs[n].worked += gap;
            n
        } else {
            self.warm += gap;
            if self.warm < WARM {
                return;
            }
            let n = self.open(work, at - self.warm);
            self.jobs[n].worked = std::mem::take(&mut self.warm);
            self.adopt();
            n
        };
        if self.jobs[n].ship.is_none() {
            self.jobs[n].ship = self.flown.clone();
        }
        self.dirty = true;
    }
    /// Log events in order. Those already in the book are skipped, so the
    /// whole log can come again and a restart loses nothing.
    pub fn record(&mut self, events: &[Event]) {
        for e in events {
            if e.kind == Kind::Claim {
                self.insure(e);
                continue;
            }
            // These have lists of their own, so an older build still reads the file.
            if e.kind == Kind::Accepted {
                let known = self.rights.iter().any(|r| r.at == e.at && r.title == e.label);
                if !known && e.label.to_lowercase().contains("salvage") {
                    self.rights.retain(|r| e.at - r.at <= KEEP);
                    self.rights.push(Right { at: e.at, title: e.label.clone(), done: false });
                    self.dirty = true;
                }
                continue;
            }
            if e.kind == Kind::Wreck {
                if !self.wrecks.iter().any(|w| w.at == e.at && w.class == e.label) {
                    self.wrecks.retain(|w| e.at - w.at <= KEEP);
                    self.wrecks.push(Wreck { at: e.at, class: e.label.clone() });
                    self.dirty = true;
                }
                continue;
            }
            if e.at < self.seen || e.at == self.seen && self.edge.contains(e) {
                continue;
            }
            if e.at > self.seen {
                self.edge.clear();
                self.seen = e.at;
            }
            self.edge.push(e.clone());
            self.dirty = true;
            match e.kind {
                Kind::Ready => self.ready(e),
                Kind::Cargo | Kind::RawOre => self.sale(e),
                Kind::Refused => self.refused(e),
                _ => {}
            }
        }
    }
    /// "2 at Levski". The game repeats orders nobody collected yet, so the
    /// number is the most that can be ready. It goes to the runs with a paid
    /// order first, then to the oldest ones with nothing refined sold.
    fn ready(&mut self, e: &Event) {
        let Some((count, place)) = e.label.split_once(" at ") else {
            return;
        };
        let count = count.parse().unwrap_or(1);
        // Most miners refine. Salvage without a known order is the last guess.
        let rank = |j: &Job| match (ordered(&self.spent, j.id).is_some_and(|o| o <= e.at), j.work) {
            (true, _) => 0,
            (false, Work::Mining) => 1,
            _ => 2,
        };
        let mut list: Vec<(i64, i64, usize, i32)> = (0..self.jobs.len())
            .filter(|n| self.jobs[*n].done.is_none() && self.jobs[*n].start <= e.at)
            .map(|n| (self.jobs[n].refined(), self.jobs[n].start, n, rank(&self.jobs[n])))
            .collect();
        let known = list.iter().any(|(.., r)| *r < 2);
        list.retain(|(sold, _, _, r)| if known { *r < 2 } else { *sold == 0 });
        if list.iter().any(|(sold, ..)| *sold == 0) {
            list.retain(|(sold, ..)| *sold == 0);
            list.sort_unstable_by_key(|(_, start, _, r)| (*r, *start));
            list.truncate(count);
        } else {
            // Everything known is sold: the rest of the latest run.
            list.sort_unstable();
            list.drain(..list.len().saturating_sub(1));
        }
        if list.is_empty() {
            // Mined while Dogleg was off.
            let n = self.open(Work::Mining, e.at);
            list.push((0, e.at, n, 1));
        }
        for (_, _, n, _) in list {
            let ready = &mut self.jobs[n].ready;
            ready.retain(|n| n.place != place);
            ready.push(Notice {
                at: e.at,
                place: place.into(),
            });
        }
    }
    fn sale(&mut self, e: &Event) {
        let work = match crate::earnings::group(e) {
            "Ore and minerals sold" => Work::Mining,
            "Salvage sold" => Work::Salvage,
            _ => return,
        };
        let live = (e.at - self.frame).abs() <= 2 * MINUTE;
        let clock = live.then_some(self.clock);
        let mut rest = (e.count, e.amount);
        if e.kind == Kind::Cargo {
            self.drain(e);
        }
        if e.kind == Kind::Cargo && e.count > 0 {
            let runs = self.buyable(e);
            // What each has first. The terminal counts a part of an SCU as a
            // whole one, so a few more can be of the same runs. If that does not
            // explain the rest, it came from somewhere else.
            let mut parts: Vec<(u64, i64)> = vec![];
            let mut over = e.count;
            for (job, sure, _) in &runs {
                let scu = over.min(*sure);
                over -= scu;
                parts.push((*job, scu));
            }
            if over <= runs.iter().map(|r| r.2).sum() {
                for (part, (.., more)) in parts.iter_mut().zip(&runs) {
                    let scu = over.min(*more);
                    over -= scu;
                    part.1 += scu;
                }
            }
            for (job, scu) in parts.into_iter().filter(|p| p.1 > 0) {
                let amount = if scu == rest.0 { rest.1 } else { e.amount * scu / e.count };
                rest = (rest.0 - scu, rest.1 - amount);
                let of = (scu < e.count).then_some(e.amount);
                self.sell(job, e, scu, amount, of, clock);
                if rest.0 == 0 {
                    return;
                }
            }
        }
        // A run whose orders are all known has nothing else to sell.
        let spent = &self.spent;
        let shut: Vec<u64> = self.jobs.iter().filter(|j| j.whole(spent, &self.of(j.id))).map(|j| j.id).collect();
        let refined = e.kind == Kind::Cargo;
        let open = |j: &&Job| {
            j.work == work && j.done.is_none() && j.start <= e.at && !(refined && shut.contains(&j.id))
        };
        let list = || self.jobs.iter().filter(open);
        let recent = |within: i64| {
            list()
                .filter(|j| !j.sales.is_empty() && e.at - j.sold() <= within)
                .max_by_key(|j| j.sold())
        };
        let unsold = || list().filter(|j| j.refined() == 0);
        let raw = e.kind == Kind::RawOre;
        let found = if raw {
            // Straight from the ship, so from the latest run.
            unsold().max_by_key(|j| j.start).or_else(|| recent(REACH))
        } else {
            list()
                .filter(|j| j.refined() > 0 && e.at - j.refined() <= TRIP)
                .max_by_key(|j| j.refined())
                .or_else(|| unsold().find(|j| !j.ready.is_empty()))
                // The notice can have come while nobody was logged in.
                .or_else(|| unsold().next())
                .or_else(|| recent(LATER))
        };
        let id = found.map(|j| j.id);
        let n = id
            .and_then(|id| self.jobs.iter().position(|j| j.id == id))
            .unwrap_or_else(|| self.open(work, e.at));
        let of = (rest.0 < e.count).then_some(e.amount);
        self.sell(self.jobs[n].id, e, rest.0, rest.1, of, clock);
    }
    /// Runs whose orders gave this material, with the SCU each can still sell
    /// and how much more the terminal's rounding can add: the load under way first, then the run sold from last, then the oldest.
    /// What the player kept can be sold later too.
    fn buyable(&self, e: &Event) -> Vec<(u64, i64, i64)> {
        let mut all = vec![];
        for j in self.jobs.iter().filter(|j| (j.done.is_none() || j.kept) && j.start <= e.at) {
            let ready = self.of(j.id).into_iter().filter(|b| b.due <= e.at + 10 * MINUTE);
            let goods = ready.flat_map(|b| &b.goods).filter(|g| g.name.eq_ignore_ascii_case(&e.label));
            let made: i64 = goods.map(|g| g.amount as i64).sum();
            let sure = (made - j.gone(&e.label)).max(0) / 100;
            let most = (made + made / 30 + 199) / 100 - j.gone(&e.label) / 100;
            if made > 0 && most > 0 {
                let recent = j.refined() > 0 && e.at - j.refined() <= TRIP;
                all.push(((j.hauling.is_none(), !recent, j.done.is_some(), j.start), (j.id, sure, most - sure)));
            }
        }
        all.sort_unstable();
        all.into_iter().map(|(_, found)| found).collect()
    }
    fn sell(&mut self, job: u64, e: &Event, scu: i64, amount: i64, of: Option<i64>, clock: Option<i64>) {
        let id = self.id();
        let Some(j) = self.jobs.iter_mut().find(|j| j.id == job && j.sales.len() < MOST_ROWS) else {
            return;
        };
        j.sales.push(Sale {
            id,
            at: e.at,
            label: e.label.clone(),
            amount,
            scu,
            place: e.place.clone(),
            paid: false,
            raw: e.kind == Kind::RawOre,
            row: None,
            of,
            clock,
        });
    }
    /// The terminal turned the last sale down.
    fn refused(&mut self, e: &Event) {
        let last = self
            .jobs
            .iter()
            .flat_map(|j| j.sales.iter().map(move |s| (s.at, s.id, s.paid || s.raw)))
            .filter(|(at, _, kept)| !kept && (0..=REFUSED).contains(&(e.at - at)))
            .max();
        if let Some((at, id, _)) = last {
            self.refill(at);
            self.take(id);
            // The other parts of the same sale.
            let parts = self.jobs.iter().flat_map(|j| &j.sales).filter(|s| s.at == at && s.of.is_some() && !s.paid);
            for id in parts.map(|s| s.id).collect::<Vec<_>>() {
                self.take(id);
            }
        }
    }
    fn take(&mut self, sale: u64) -> Option<(Sale, Work)> {
        for n in 0..self.jobs.len() {
            let j = &mut self.jobs[n];
            if let Some(i) = j.sales.iter().position(|s| s.id == sale) {
                let found = (j.sales.remove(i), j.work);
                // A job that was only this sale goes with it.
                if j.fresh() && j.worked == 0 {
                    self.jobs.remove(n);
                }
                return Some(found);
            }
        }
        None
    }
    /// Whether the balance could still confirm a sale.
    pub fn unsettled(&self, from: i64) -> bool {
        let mut sales = self.jobs.iter().flat_map(|j| &j.sales);
        sales.any(|s| !s.paid && s.at >= from)
    }
    /// A balance change the log explained: raw ore by its time, any other sale
    /// by its exact amount.
    pub fn settle(&mut self, at: i64, delta: i64, label: &str) {
        let used = self.jobs.iter().flat_map(|j| &j.sales).any(|s| s.row == Some(at));
        if delta > 0 && !used {
            let same = |s: &&mut Sale| {
                !s.paid
                    && s.label == label
                    && (s.raw && s.amount == 0 || (s.of.unwrap_or(s.amount) - delta).abs() <= 1)
                    && (-5_000..=90_000).contains(&(at - s.at))
            };
            let sales = self.jobs.iter_mut().flat_map(|j| &mut j.sales);
            if let Some(s) = sales.filter(same).min_by_key(|s| s.at) {
                if s.of.is_none() {
                    s.amount = delta;
                }
                s.paid = true;
                s.row = Some(at);
                self.dirty = true;
                let whole = s.of.map(|of| (s.at, of));
                let sales = self.jobs.iter_mut().flat_map(|j| &mut j.sales);
                for s in sales.filter(|s| s.label == label && s.of.is_some() && s.of.map(|of| (s.at, of)) == whole) {
                    (s.paid, s.row) = (true, Some(at));
                }
            }
        }
    }
    /// Every income and cost with a ship behind it, as Earnings counts them for
    /// its Ships tab. A cost is below zero.
    pub fn by_ship(&self) -> Vec<Entry> {
        let mut all = vec![];
        for j in &self.jobs {
            let earned: i64 = j.sales.iter().map(|s| s.amount).sum();
            if let Some(craft) = j.ship.as_ref().filter(|c| !c.class.is_empty() && earned > 0) {
                let fees: i64 = self.spent.iter().filter(|s| s.job == Some(j.id)).map(|s| s.amount).sum();
                let work = if j.work == Work::Mining { "Mining" } else { "Salvage" };
                all.push(Entry { craft: craft.clone(), at: j.start, amount: earned - fees, cost: false, group: work.into(), label: work.into() });
            }
        }
        for t in &self.takes {
            if let Some(craft) = t.ship.as_ref().filter(|c| !c.class.is_empty()) {
                let label = if t.label.is_empty() { &t.group } else { &t.label };
                all.push(Entry { craft: craft.clone(), at: t.at, amount: t.amount, cost: false, group: t.group.clone(), label: label.clone() });
            }
        }
        for s in self.spent.iter().filter(|s| s.used == Use::Service && !s.class.is_empty()) {
            // The same mix of services counts together.
            let mut what: Vec<_> = s.what.split(", ").collect();
            what.sort_unstable();
            let what = what.join(", ");
            let craft = Craft { class: s.class.clone(), ship: s.ship.clone() };
            all.push(Entry { craft, at: s.at, amount: -s.amount, cost: true, group: what.clone(), label: what });
        }
        for p in self.parts.iter().filter(|p| !p.class.is_empty()) {
            let craft = Craft { class: p.class.clone(), ship: p.ship.clone() };
            let label = format!("{} × {}", p.n, p.label);
            all.push(Entry { craft, at: p.at, amount: -p.amount, cost: true, group: PARTS.into(), label });
        }
        all.sort_by_key(|e| std::cmp::Reverse(e.at));
        all
    }
    /// When a ship was claimed on insurance, by its class.
    pub fn claims(&self) -> Vec<(String, i64)> {
        self.claims.iter().filter_map(|c| Some((c.ship.as_ref()?.class.clone(), c.at))).collect()
    }
    pub fn view(&self, at: i64) -> Value {
        let mut list: Vec<&Job> = self.jobs.iter().collect();
        list.sort_by_key(|j| std::cmp::Reverse((j.done.is_none(), j.start)));
        let hauls = self.hauls();
        let all = list.iter().map(|j| {
            let mut v = j.view(at, &self.spent, &self.broken(j), &self.of(j.id), self.stored(j.id));
            v["haul"] = self.hauled(j, &hauls);
            v
        });
        all.collect()
    }
    pub fn edit(&mut self, edit: Edit, at: i64) -> Result<(), StatusCode> {
        let find = |jobs: &[Job], id| {
            jobs.iter().position(|j| j.id == id).ok_or(StatusCode::NOT_FOUND)
        };
        match edit {
            Edit::Done { job, kept } => {
                let n = find(&self.jobs, job)?;
                self.jobs[n].done = Some(at);
                self.jobs[n].kept = kept;
            }
            Edit::Reopen { job } => {
                let n = find(&self.jobs, job)?;
                self.jobs[n].done = None;
                self.jobs[n].kept = false;
                self.jobs[n].reopened = true;
            }
            Edit::Delete { job } => {
                let n = find(&self.jobs, job)?;
                self.jobs.remove(n);
                // A cost stays a cost. It only belongs to no job any more.
                for s in self.spent.iter_mut().filter(|s| s.job == Some(job)) {
                    s.job = None;
                }
            }
            Edit::Amount { sale, amount } => {
                if !(0..=1000000000000).contains(&amount) {
                    return Err(StatusCode::BAD_REQUEST);
                }
                let mut sales = self.jobs.iter_mut().flat_map(|j| &mut j.sales);
                let s = sales
                    .find(|s| s.id == sale && s.raw && !s.paid)
                    .ok_or(StatusCode::NOT_FOUND)?;
                s.amount = amount;
                if amount == 0 {
                    self.take(sale);
                }
            }
            Edit::Move { sale, job } => {
                let from = self
                    .jobs
                    .iter()
                    .find(|j| j.sales.iter().any(|s| s.id == sale))
                    .ok_or(StatusCode::NOT_FOUND)?;
                if let Some(id) = job {
                    let to = &self.jobs[find(&self.jobs, id)?];
                    if to.work != from.work || to.sales.len() >= MOST_ROWS {
                        return Err(StatusCode::CONFLICT);
                    }
                    if to.id == from.id {
                        return Ok(());
                    }
                }
                let (sale, work) = self.take(sale).ok_or(StatusCode::NOT_FOUND)?;
                let n = match job {
                    Some(id) => find(&self.jobs, id)?,
                    None => self.open(work, sale.at),
                };
                self.jobs[n].sales.push(sale);
                self.jobs[n].sales.sort_by_key(|s| s.at);
            }
            // Needs the ship's name, so the caller resolves it.
            Edit::Ship { .. } => return Err(StatusCode::BAD_REQUEST),
        }
        self.dirty = true;
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    /// Everything is sold, or the rest is kept.
    Done {
        job: u64,
        #[serde(default)]
        kept: bool,
    },
    Reopen { job: u64 },
    Delete { job: u64 },
    /// What raw ore sold for, when nobody watched the balance. Zero takes a
    /// sale that did not happen away.
    Amount { sale: u64, amount: i64 },
    /// Another job for a sale, or a new one of its own.
    Move { sale: u64, job: Option<u64> },
    /// The ship of a job or a payout. A blank class means no ship.
    Ship {
        #[serde(default)]
        job: Option<u64>,
        #[serde(default)]
        take: Option<u64>,
        class: String,
    },
}

fn told(at: i64, kind: Kind, amount: i64, count: i64, label: &str, place: &str) -> Event {
    Event {
        at,
        kind,
        amount,
        count,
        label: label.into(),
        place: place.into(),
    }
}
/// The jobs the simulator shows. Every figure is made up.
pub fn sample(now: i64) -> Book {
    let mut book = Book::default();
    book.fly("MISC_Prospector", "Prospector", now);
    let ago = |hours: i64| now - hours * HOUR;
    let mut run = |from: i64, minutes: i64, events: &[Event]| {
        for n in 0..=minutes * 60 {
            book.beat(Some(Work::Mining), from + n * 1000);
        }
        book.beat(None, from);
        book.record(events);
    };
    let ore = "Levski Refinery OreSales";
    let desk = "Levski CargoOffice Commodities";
    run(
        ago(30),
        50,
        &[
            told(ago(29), Kind::RawOre, 0, 1, "Raw ore", ore),
            told(ago(21), Kind::Ready, 0, 1, "1 at Levski", ""),
            told(ago(20), Kind::Cargo, 81_624, 3, "Taranite", desk),
            told(ago(20) + MINUTE, Kind::Cargo, 46_772, 2, "Borase", desk),
            told(ago(20) + 2 * MINUTE, Kind::Cargo, 12_756, 1, "Borase", desk),
        ],
    );
    run(
        ago(5),
        35,
        &[told(ago(4), Kind::RawOre, 0, 1, "Raw ore", ore)],
    );
    book.settle(ago(29) + 1000, 937, "Raw ore");
    book.settle(ago(20) + 1000, 81_624, "Taranite");
    // A salvage run on a bought claim, with its load at the refinery now.
    for n in 0..=20 * 60 {
        book.beat(Some(Work::Salvage), ago(3) + n * 1000);
    }
    book.beat(None, ago(3));
    let vulture = Craft { class: "DRAK_Vulture".into(), ship: "Vulture".into() };
    if let Some(j) = book.jobs.last_mut() {
        j.ship = Some(vulture);
        j.landed = Some(ago(2));
    }
    let claim = ago(3) - 20 * MINUTE;
    book.record(&[
        told(claim, Kind::Accepted, 0, 1, "Claim #10001: Origin 400i Salvage Rights", ""),
        told(ago(3) + 15 * MINUTE, Kind::Wreck, 0, 1, "ORIG_400i", ""),
    ]);
    book.close_right(claim, Some((claim + 500, 10_000)));
    let salvage = book.jobs.last().map(|j| j.id);
    book.spend(Spend {
        at: ago(2) + 10 * MINUTE,
        amount: 21_300,
        used: Use::Refinery,
        what: "Refinery fee".into(),
        ship: String::new(),
        class: String::new(),
        job: salvage,
        guess: false,
    });
    book.refining(Batch {
        place: "Levski".into(),
        goods: vec![Good { name: "Construction Materials".into(), quality: None, amount: 4_820 }],
        due: now + 95 * MINUTE,
        start: Some(ago(2) + 10 * MINUTE),
        slack: MINUTE,
        seen: ago(1),
        whole: true,
        ..Default::default()
    });
    // A run of the day before yesterday. Another ship took its goods to another
    // system, and a part of them is not sold yet.
    for n in 0..=30 * 60 {
        book.beat(Some(Work::Salvage), ago(50) + n * 1000);
    }
    book.beat(None, ago(50));
    let hauled = book.jobs.last().map(|j| j.id);
    if let Some(j) = book.jobs.last_mut() {
        j.ship = Some(Craft { class: "AEGS_Reclaimer".into(), ship: "Reclaimer".into() });
    }
    book.spend(Spend {
        at: ago(48),
        amount: 63_743,
        used: Use::Refinery,
        what: "Refinery fee".into(),
        ship: String::new(),
        class: String::new(),
        job: hauled,
        guess: false,
    });
    book.refining(Batch {
        place: "Levski".into(),
        goods: vec![Good { name: "Construction Materials".into(), quality: None, amount: 21_513 }],
        due: ago(33),
        start: Some(ago(48)),
        slack: MINUTE,
        seen: ago(40),
        whole: true,
        ..Default::default()
    });
    book.flights.push(Flight {
        craft: Craft { class: "CRUS_Starlifter_C2".into(), ship: "C2 Hercules Starlifter".into() },
        start: ago(26),
        end: ago(25),
        began: 0,
        ended: HOUR,
        from: "Levski".into(),
        to: "Everus Harbor".into(),
    });
    (book.frame, book.clock) = (ago(25) + 12 * MINUTE, HOUR + 12 * MINUTE);
    let sold = told(book.frame, Kind::Cargo, 1_560_000, 120, "Construction Materials", "Everus Harbor Admin");
    book.sale(&sold);
    book.settle(sold.at + 1000, 1_560_000, "Construction Materials");
    // As the list keeps its runs in order.
    book.jobs.sort_by_key(|j| j.start);
    // The rest of that load is still on board, and there were supplies before.
    book.stow();
    let c2 = Craft { class: "CRUS_Starlifter_C2".into(), ship: "C2 Hercules Starlifter".into() };
    for l in &mut book.lots {
        l.craft = Some(c2.clone());
    }
    let _ = book.add("Construction Materials", 6_000, "Levski", To::Storage, ago(1));
    book.undo = None;
    let mut spend = |at, amount, used, what: &str, ship: &str, class: &str, guess| {
        book.spend(Spend {
            at,
            amount,
            used,
            what: what.into(),
            ship: ship.into(),
            class: class.into(),
            job: (used == Use::Refinery).then_some(1),
            guess,
        })
    };
    spend(ago(29) + MINUTE, 8_400, Use::Refinery, "Refinery fee", "", "", false);
    let (ship, class) = ("Aurora Mk II", "RSI_Aurora_Mk2");
    spend(ago(28), 2_310, Use::Service, "Hydrogen refuel", ship, class, false);
    spend(ago(25) + 20 * MINUTE, 18_650, Use::Service, "Quantum refuel", "C2 Hercules Starlifter", "CRUS_Starlifter_C2", true);
    spend(ago(3), 5_420, Use::Service, "Quantum refuel, Repair", ship, class, true);
    book.dirty = false;
    book
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: i64 = 1_800_000_000_000;
    fn mine(book: &mut Book, from: i64, minutes: i64) {
        for n in 0..=minutes * 60 {
            book.beat(Some(Work::Mining), from + n * 1000);
        }
        book.beat(Some(Work::Mining), from + 10 * HOUR);
        book.beat(None, from + 10 * HOUR);
    }
    fn raw(at: i64) -> Event {
        told(at, Kind::RawOre, 0, 1, "Raw ore", "Levski Refinery OreSales")
    }
    fn ready(at: i64, label: &str) -> Event {
        told(at, Kind::Ready, 0, 1, label, "")
    }
    fn sale(at: i64, label: &str, amount: i64) -> Event {
        told(at, Kind::Cargo, amount, 1, label, "Levski")
    }
    fn fee(at: i64, amount: i64, job: u64) -> Spend {
        Spend {
            at,
            amount,
            used: Use::Refinery,
            what: String::new(),
            ship: String::new(),
            class: String::new(),
            job: Some(job),
            guess: false,
        }
    }
    fn stages(b: &Book, at: i64) -> Vec<String> {
        let v = b.view(at);
        let list = v.as_array().unwrap().iter();
        list.map(|j| format!("{} {}", j["stage"].as_str().unwrap(), j["earned"])).collect()
    }
    #[test]
    fn the_log_settles_whose_claim_it_was() {
        let craft = |c: &str| Craft { class: c.into(), ship: c.into() };
        let claim = |at, id: &str, ship: Option<&str>| Claim { at, id: id.into(), ship: ship.map(craft), done: false };
        let cost = |at, class: &str, guess| Spend {
            at, amount: 5, used: Use::Service, what: INSURANCE.into(), ship: class.into(), class: class.into(), job: None, guess,
        };
        let t = 10_000_000;
        let mut b = Book {
            claims: vec![claim(t, "a", None), claim(t + 600_000, "b", Some("Wrong")), claim(t + 1_200_000, "c", Some("Said"))],
            spent: vec![cost(t + 600_500, "Wrong", true), cost(t + 1_200_500, "Said", false)],
            ..Default::default()
        };
        for at in [t, t + 600_000, t + 1_200_000, t + 9_000_000] {
            b.name_claim(at, &craft("Right"));
        }
        let ships: Vec<_> = b.claims.iter().map(|c| c.ship.as_ref().unwrap().class.as_str()).collect();
        assert_eq!(ships, ["Right", "Right", "Said"], "what the player said stays");
        assert_eq!((b.spent[0].class.as_str(), b.spent[1].class.as_str()), ("Right", "Said"));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn follows_a_run_over_days() {
        let mut b = Book::default();
        // A glance at the mining mode is no job.
        mine(&mut b, T, 0);
        assert!(b.jobs.is_empty());
        mine(&mut b, T, 20);
        assert_eq!((b.jobs.len(), b.jobs[0].worked), (1, 20 * MINUTE));
        assert_eq!(stages(&b, T), ["working 0"]);
        // Some raw ore is sold. The balance tells for how much.
        let log = [raw(T + HOUR)];
        b.record(&log);
        assert!(b.unsettled(T));
        b.settle(T + HOUR + 900, 937, "Raw ore");
        assert_eq!(stages(&b, T + HOUR), ["selling 937"]);
        // The next run starts before the refined ore of the first is sold.
        mine(&mut b, T + 3 * HOUR, 10);
        b.record(&[ready(T + DAY, "1 at Levski")]);
        assert_eq!(stages(&b, T + DAY), ["working 0", "collect 937"]);
        // A repeated notice adds nothing. A higher count means the other run too.
        b.record(&[ready(T + DAY + 1, "1 at Levski")]);
        assert_eq!(b.jobs[0].ready.len(), 1);
        assert!(b.jobs[1].ready.is_empty());
        b.record(&[ready(T + DAY + HOUR, "2 at Levski")]);
        assert_eq!(stages(&b, T + DAY + HOUR), ["collect 0", "collect 937"]);
        let sold = [sale(T + 2 * DAY, "Gold", 500), sale(T + 2 * DAY + MINUTE, "Borase", 70)];
        b.record(&sold);
        assert_eq!(stages(&b, T + 2 * DAY + MINUTE), ["collect 0", "selling 1507"]);
        assert_eq!(stages(&b, T + 3 * DAY)[1], "confirm 1507");
        // The same log again after a restart adds nothing.
        let text = serde_json::to_vec(&b).unwrap();
        let mut b: Book = serde_json::from_slice(&text).unwrap();
        assert!(!b.upgrade());
        b.record(&log);
        b.record(&sold);
        assert_eq!(stages(&b, T + 3 * DAY)[1], "confirm 1507");
        // The second run sells without the first one being closed.
        b.record(&[sale(T + 4 * DAY + HOUR, "Iron", 9)]);
        assert_eq!(stages(&b, T + 4 * DAY + HOUR), ["selling 9", "confirm 1507"]);
        // One more order of the latest run turns up.
        b.record(&[ready(T + 5 * DAY, "1 at Levski")]);
        assert_eq!(stages(&b, T + 5 * DAY), ["collect 9", "confirm 1507"]);
    }
    fn salvage(book: &mut Book, from: i64, minutes: i64) {
        for n in 0..=minutes * 60 {
            book.beat(Some(Work::Salvage), from + n * 1000);
        }
        book.beat(None, from + minutes * MINUTE);
    }
    #[test]
    fn follows_salvage_through_the_refinery() {
        let mut b = Book { salvage: true, ..Default::default() };
        let craft = Craft { class: "R".into(), ship: "Reclaimer".into() };
        let took = |at: i64, title: &str| told(at, Kind::Accepted, 0, 1, title, "");
        let log = [
            took(T, "Serious Salvage Offer: Origin 890 Jump"),
            took(T + 1, "Retake Boarded Vessel"),
            told(T + 21 * MINUTE, Kind::Wreck, 0, 1, "ORIG_890Jump", ""),
            took(T + 40 * MINUTE, "Serious Salvage Offer: Origin 890 Jump"),
        ];
        b.record(&log);
        b.record(&log);
        assert_eq!((b.rights(), b.wrecks.len()), (vec![T, T + 40 * MINUTE], 1));
        // The first claim is bought before there is a run to give it to.
        b.close_right(T, Some((T + 400, 10_000)));
        assert_eq!(b.spent[0].job, None);
        b.fly("R", "Reclaimer", T);
        b.land("R", Some(true), "", T);
        b.land("R", Some(false), "", T + MINUTE);
        salvage(&mut b, T + 20 * MINUTE, 5);
        b.close_right(T + 40 * MINUTE, Some((T + 40 * MINUTE + 400, 10_000)));
        salvage(&mut b, T + 50 * MINUTE, 5);
        // Another ship's landing says nothing about this load.
        b.land("X", Some(false), "", T + 55 * MINUTE);
        b.land("X", Some(true), "", T + 56 * MINUTE);
        assert_eq!(b.jobs[0].landed, None);
        b.land("R", Some(false), "", T + 57 * MINUTE);
        b.land("R", Some(true), "", T + HOUR);
        assert_eq!((b.jobs.len(), b.jobs[0].landed, &b.jobs[0].ship), (1, Some(T + HOUR), &Some(craft)));
        let id = b.jobs[0].id;
        let v = b.view(T + HOUR);
        assert_eq!((v[0]["stage"].as_str(), v[0]["fees"].as_i64()), (Some("working"), Some(20_000)));
        assert_eq!(v[0]["wrecks"], json!([{"at":T + 21 * MINUTE,"class":"ORIG_890Jump"}]));
        assert!(b.has(id));
        b.spend(fee(T + 2 * HOUR, 63_743, id));
        assert_eq!(stages(&b, T + 2 * HOUR), ["refining 0"]);
        // Work after that is another run, and so is mining. The order still
        // finishes for the run that paid it, however often the game says so.
        salvage(&mut b, T + 5 * HOUR, 5);
        for n in 0..=5 * 60 {
            b.beat(Some(Work::Mining), T + 6 * HOUR + n * 1000);
        }
        b.record(&[ready(T + DAY, "1 at Levski"), ready(T + DAY + 1, "1 at Levski")]);
        assert_eq!(stages(&b, T + DAY + 1), ["working 0", "working 0", "collect 0"]);
        b.record(&[sale(T + DAY + HOUR, "Construction Materials", 90_000)]);
        assert_eq!(stages(&b, T + DAY + HOUR), ["working 0", "working 0", "selling 90000"]);
        b.edit(Edit::Done { job: id, kept: true }, T + 2 * DAY).unwrap();
        assert_eq!(b.view(T)[2]["kept"], true);
        b.edit(Edit::Reopen { job: id }, T + 2 * DAY).unwrap();
        assert!(!b.jobs[0].kept);
        // The same log again changes nothing.
        let text = serde_json::to_string(&b).unwrap();
        let mut b: Book = serde_json::from_str(&text).unwrap();
        b.record(&log);
        assert!(b.rights().is_empty() && b.wrecks.len() == 1 && b.spent.len() == 3);
    }
    #[test]
    fn orders_seen_on_the_screen() {
        let good = |name: &str, amount| Good { name: name.into(), quality: Some(500), amount };
        let seen = |goods: &[Good], at: i64, start: Option<i64>| Batch {
            place: "Levski".into(),
            goods: goods.into(),
            due: T + 10 * HOUR,
            start,
            slack: MINUTE,
            seen: at,
            whole: start.is_some(),
            ..Default::default()
        };
        let mut b = Book { salvage: true, ..Default::default() };
        mine(&mut b, T, 10);
        let id = b.jobs[0].id;
        assert_eq!((b.unrefined(T + HOUR), b.unrefined(T - 1)), (Some(id), None));
        // The first half of a long list, before the player said what was paid.
        b.refining(seen(&[good("Gold", 100), good("Iron", 90)], T + HOUR, None));
        assert_eq!((b.loose(T + HOUR).len(), b.view(T + HOUR)[0]["batches"].as_array().unwrap().len()), (1, 0));
        b.spend(fee(T + HOUR - 5000, 900, id));
        b.spend(fee(T + 9 * HOUR, 100, id));
        b.refining(seen(&[good("Iron", 90), good("Tin", 80)], T + HOUR + 1000, None));
        let v = b.view(T + 2 * HOUR);
        assert_eq!((v[0]["batches"][0]["goods"].as_array().unwrap().len(), v[0]["stage"].as_str()), (3, Some("refining")));
        assert!(b.loose(T + 2 * HOUR).is_empty() && b.batches.len() == 1);
        // A look that changes nothing is not saved again.
        b.dirty = false;
        b.refining(seen(&[good("Tin", 80)], T + HOUR + 2000, None));
        assert!(!b.dirty);
        // Done by its own time, also when the game says nothing.
        assert_eq!(stages(&b, T + 11 * HOUR), ["collect 0"]);
        // Another order finds its payment by the time it began.
        b.refining(Batch { due: T + 20 * HOUR, ..seen(&[good("Gold", 7)], T + 9 * HOUR + MINUTE, Some(T + 9 * HOUR + 30_000)) });
        assert_eq!(b.batches[1].fee, Some(T + 9 * HOUR));
        // Without the payment it belongs to no run.
        b.unspend(T + 9 * HOUR);
        assert_eq!(b.loose(T + 12 * HOUR).len(), 1);
        let text = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Book>(&text).unwrap().batches, b.batches);
    }
    fn play(b: &mut Book, from: i64, minutes: i64) {
        for n in 0..=minutes * 60 {
            b.tick(true, from + n * 1000);
        }
    }
    fn fly(b: &mut Book, class: &str, from: &str, to: &str, at: i64, minutes: i64) {
        b.fly(class, class, at);
        b.tick(true, at);
        b.land(class, Some(false), from, at);
        play(b, at, minutes);
        b.land(class, Some(true), to, at + minutes * MINUTE);
    }
    fn sold(at: i64, scu: i64, place: &str) -> Event {
        told(at, Kind::Cargo, scu * 12_000, scu, "Construction Materials", place)
    }
    /// A salvage run at `from` with an order done four hours later.
    fn refined(b: &mut Book, from: i64, amount: u64) -> u64 {
        salvage(b, from, 10);
        let id = b.jobs.last().unwrap().id;
        b.spend(fee(from + HOUR, 60_000, id));
        b.refining(Batch {
            place: "Levski".into(),
            goods: vec![Good { name: "Construction Materials".into(), quality: None, amount }],
            due: from + 4 * HOUR,
            start: Some(from + HOUR),
            slack: MINUTE,
            seen: from + 2 * HOUR,
            whole: true,
            ..Default::default()
        });
        id
    }
    #[test]
    fn hauled_by_another_ship_and_sold_in_parts() {
        let mut b = Book { salvage: true, ..Default::default() };
        b.fly("R", "R", T);
        let id = refined(&mut b, T, 21_513);
        // Another ship does something else first. The C2 comes a day later.
        fly(&mut b, "X", "Levski", "Levski", T + 5 * HOUR, 30);
        let day = T + DAY;
        fly(&mut b, "C2", "Levski", "Stanton Gateway", day, 40);
        fly(&mut b, "C2", "Stanton Gateway", "Everus Harbor", day + HOUR, 20);
        play(&mut b, day + 80 * MINUTE, 10);
        let first = sold(day + 90 * MINUTE, 100, "Everus Harbor Admin");
        b.record(&[first.clone()]);
        b.settle(first.at + 500, 1_200_000, &first.label);
        let service = |at, amount, class: &str| Spend { used: Use::Service, class: class.into(), ship: class.into(), job: None, ..fee(at, amount, 0) };
        b.spend(service(day + 95 * MINUTE, 7_000, "C2"));
        b.spend(service(day + 96 * MINUTE, 900, "X"));
        let at = day + 95 * MINUTE;
        let v = b.view(at);
        // From the takeoff to the sale, less what was not played.
        assert_eq!(v[0]["haul"], json!({"ships":["C2"],"stops":["Levski","Stanton Gateway","Everus Harbor"],"flights":2,"time":70 * MINUTE,"cost":7_000}));
        assert_eq!(v[0]["left"], json!([{"name":"Construction Materials","amount":11_513}]));
        // A quiet terminal does not end a run with goods left, for weeks.
        assert_eq!(stages(&b, day + 10 * DAY), ["selling 1200000"]);
        // The rest goes elsewhere, twenty days later, over a restart.
        let text = serde_json::to_string(&b).unwrap();
        let mut b: Book = serde_json::from_str(&text).unwrap();
        let late = T + 21 * DAY;
        fly(&mut b, "C2", "Everus Harbor", "Port Tressler", late, 15);
        b.record(&[sold(late + 15 * MINUTE, 116, "Port Tressler Admin")]);
        let v = b.view(late + HOUR);
        assert_eq!((v[0]["id"].as_u64(), v[0]["earned"].as_i64(), v[0]["left"].as_array().unwrap().len()), (Some(id), Some(216 * 12_000), 0));
        assert_eq!((v[0]["haul"]["flights"].as_i64(), v[0]["haul"]["time"].as_i64()), (Some(3), Some(85 * MINUTE)));
        assert_eq!((v.as_array().unwrap().len(), v[0]["stage"].as_str()), (1, Some("confirm")));
    }
    #[test]
    fn one_load_of_two_runs() {
        let mut b = Book { salvage: true, ..Default::default() };
        b.fly("R", "R", T);
        let one = refined(&mut b, T, 10_000);
        let two = refined(&mut b, T + 10 * HOUR, 30_000);
        let day = T + DAY;
        b.tick(true, day);
        let c2 = To::Ship(Craft { class: "C2".into(), ship: "C2".into() });
        for id in b.batches.iter().map(|b| b.id).collect::<Vec<_>>() {
            b.collect(id, c2.clone(), day).unwrap();
        }
        play(&mut b, day, 30);
        assert_eq!(stages(&b, day), ["hauling 0", "hauling 0"]);
        fly(&mut b, "C2", "Levski", "Everus Harbor", day + 30 * MINUTE, 30);
        // Loading counts too, once the player says it began. Until it is sold
        // each run bears as much as it has on board.
        let v = b.view(day + HOUR);
        assert_eq!((&v[0]["haul"]["time"], &v[1]["haul"]["time"]), (&json!(45 * MINUTE), &json!(15 * MINUTE)));
        // More than both runs made: the rest was from before.
        let all = sold(day + HOUR, 500, "Everus Harbor Admin");
        b.record(&[all.clone()]);
        let scu = |b: &Book, id| b.jobs.iter().find(|j| j.id == id).unwrap().sales.iter().map(|s| (s.scu, s.amount)).collect::<Vec<_>>();
        let (a, c) = (scu(&b, one), scu(&b, two));
        assert_eq!((b.jobs.len(), a.len(), c.len()), (3, 1, 1));
        assert_eq!(b.jobs.iter().flat_map(|j| &j.sales).map(|s| s.amount).sum::<i64>(), 6_000_000);
        assert!((100..=105).contains(&a[0].0) && (300..=312).contains(&c[0].0));
        // One payment settles every part, and the haul is shared by them.
        b.settle(day + HOUR + 500, 6_000_000, &all.label);
        assert!(b.jobs.iter().flat_map(|j| &j.sales).all(|s| s.paid) && scu(&b, one) == a);
        let v = b.view(day + HOUR);
        let time: i64 = v.as_array().unwrap().iter().filter_map(|j| j["haul"]["time"].as_i64()).sum();
        // Goods from before bear their part too, so nothing of the hour is lost.
        assert!((time - HOUR).abs() < 4, "{time}");
        // A refused sale takes all of its parts away.
        let no = sold(day + 2 * HOUR, 9, "Everus Harbor Admin");
        b.record(&[no, told(day + 2 * HOUR + 900, Kind::Refused, 0, 1, "", "")]);
        assert_eq!(b.jobs.iter().flat_map(|j| &j.sales).count(), 3);
    }
    /// The owner's way: a Reclaimer run a day, each refined at Levski, then one C2.
    fn four_loads() -> (Book, i64) {
        let mut b = Book { salvage: true, ..Default::default() };
        for (day, amount) in [(0, 21_513), (1, 18_340), (2, 22_177), (4, 6_990)] {
            b.fly("R", "Reclaimer", T + day * DAY);
            let id = refined(&mut b, T + day * DAY, amount);
            // The notice repeats for what was not collected at each login.
            b.record(&[ready(T + day * DAY + 5 * HOUR, &format!("{} at Levski", b.jobs.len()))]);
            assert_eq!(b.jobs.last().unwrap().id, id);
        }
        let open = vec!["collect 0"; 4];
        assert_eq!(stages(&b, T + 5 * DAY), open);
        let v = b.stock(T + 5 * DAY);
        assert_eq!(v["orders"].as_array().unwrap().iter().filter(|o| o["ready"] == true).filter_map(|o| o["amount"].as_i64()).sum::<i64>(), 69_020);
        assert_eq!(v["yields"], json!({"ship":"Reclaimer","runs":4,"amount":17_255}));
        let day = T + 6 * DAY;
        fly(&mut b, "C2", "Levski", "Pyro Gateway", day, 50);
        fly(&mut b, "C2", "Pyro Gateway", "Everus Harbor", day + HOUR, 40);
        play(&mut b, day + 100 * MINUTE, 20);
        (b, day + 2 * HOUR)
    }
    fn totals(b: &Book, at: i64) -> (i64, i64, i64) {
        let v = b.view(at);
        let sum = |f: &dyn Fn(&Value) -> i64| v.as_array().unwrap().iter().map(f).sum();
        (sum(&|j| j["earned"].as_i64().unwrap()), sum(&|j| j["haul"]["time"].as_i64().unwrap()), sum(&|j| j["haul"]["cost"].as_i64().unwrap()))
    }
    fn fuel(b: &mut Book, at: i64, amount: i64) {
        b.spend(Spend { used: Use::Service, class: "C2".into(), ship: "C2".into(), job: None, ..fee(at, amount, 0) });
    }
    #[test]
    fn four_runs_one_haul_one_sale() {
        let (mut b, at) = four_loads();
        // 690.2 SCU in boxes, each counted up to a whole SCU.
        let all = sold(at, 692, "Everus Harbor Admin");
        b.record(&[all.clone()]);
        b.settle(at + 500, all.amount, &all.label);
        fuel(&mut b, at + 5 * MINUTE, 20_000);
        assert_eq!(b.jobs.len(), 4);
        assert!(b.jobs.iter().all(|j| j.sales.iter().all(|s| s.paid)));
        let (earned, time, cost) = totals(&b, at);
        assert_eq!(earned, 692 * 12_000);
        // 50 and 40 minutes in the air, a stop between them and the terminal.
        assert!((time - 110 * MINUTE).abs() < 10 && (cost - 20_000).abs() < 4, "{time} {cost}");
        // The largest run bears the largest part.
        let v = b.view(at);
        let of = |n: usize| v[n]["haul"]["time"].as_i64().unwrap();
        assert!(of(1) > of(3) && of(3) > of(2) && of(2) > of(0));
        // All of them close by themselves, and one opened again stays open.
        b.sweep(at + HOUR);
        assert!(b.jobs.iter().all(|j| j.done.is_some()));
        let id = b.jobs[0].id;
        b.edit(Edit::Reopen { job: id }, at + HOUR).unwrap();
        b.sweep(at + 2 * HOUR);
        assert!(b.jobs[0].done.is_none());
    }
    #[test]
    fn four_runs_sold_in_parts() {
        let (mut b, at) = four_loads();
        for n in 0..5 {
            b.record(&[sold(at + n * 1000, 60, "Everus Harbor Admin")]);
        }
        assert_eq!(b.view(at + HOUR).as_array().unwrap().iter().filter(|j| j["done"].is_null()).count(), 4);
        b.sweep(at + 2 * HOUR);
        assert!(b.jobs[0].done.is_some() && b.jobs[1..].iter().all(|j| j.done.is_none()));
        // The rest at the next stop, two days and a restart later.
        let mut b: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        let late = at + 2 * DAY;
        fly(&mut b, "C2", "Everus Harbor", "Port Tressler", late, 30);
        b.record(&[sold(late + 30 * MINUTE, 390, "Port Tressler Admin")]);
        fuel(&mut b, late + 40 * MINUTE, 9_000);
        let (earned, time, cost) = totals(&b, late + HOUR);
        assert_eq!((b.jobs.len(), earned), (4, 690 * 12_000));
        assert!((time - 140 * MINUTE).abs() < 10 && (cost - 9_000).abs() < 4, "{time} {cost}");
        b.sweep(late + 2 * HOUR);
        assert!(b.jobs.iter().all(|j| j.done.is_some()));
    }
    #[test]
    fn a_run_nobody_read_takes_the_rest() {
        // One of the orders was never looked at, so its goods are not known.
        let (mut b, at) = four_loads();
        let id = b.jobs[1].id;
        b.batches.remove(1);
        let v = b.stock(at - HOUR);
        assert_eq!((v["unread"].as_array().unwrap().len(), v["orders"].as_array().unwrap().len()), (1, 3));
        b.record(&[sold(at, 692, "Everus Harbor Admin")]);
        let got = b.jobs.iter().find(|j| j.id == id).unwrap().gone("Construction Materials");
        assert!((17_000..=19_000).contains(&got), "{got}");
        b.sweep(at + HOUR);
        let v = b.stock(at + HOUR);
        assert_eq!((&v["orders"], &v["storage"], &v["unread"]), (&json!([]), &json!([]), &json!([])));
        assert_eq!(b.jobs.iter().filter(|j| j.done.is_none()).map(|j| j.id).collect::<Vec<_>>(), [id]);
    }
    #[test]
    fn kept_goods_can_still_be_sold() {
        let mut b = Book { salvage: true, ..Default::default() };
        let id = refined(&mut b, T, 5_000);
        b.edit(Edit::Done { job: id, kept: true }, T + DAY).unwrap();
        b.record(&[sold(T + 9 * DAY, 50, "Levski CargoOffice Commodities")]);
        let v = b.view(T + 9 * DAY);
        // Sold where it was refined, so nothing was hauled.
        assert_eq!((b.jobs.len(), v[0]["earned"].as_i64(), &v[0]["haul"]), (1, Some(600_000), &Value::Null));
    }
    #[test]
    fn rounding_is_no_leftover() {
        let mut b = Book { salvage: true, ..Default::default() };
        let id = refined(&mut b, T, 23_133);
        let small = refined(&mut b, T + 10 * HOUR, 50);
        let at = T + DAY;
        b.record(&[sold(at, 230, "Everus Harbor Admin")]);
        b.edit(Edit::Done { job: id, kept: true }, at).unwrap();
        b.edit(Edit::Done { job: small, kept: true }, at).unwrap();
        let state = |b: &Book, id: u64| {
            let v = b.view(at + 2 * HOUR);
            let j = v.as_array().unwrap().iter().find(|j| j["id"] == id).unwrap().clone();
            (j["kept"].as_bool().unwrap(), j["left"].as_array().unwrap().len())
        };
        // More than one SCU is still there, and so is a little nobody sold.
        b.sweep(at + 2 * HOUR);
        assert_eq!((state(&b, id), state(&b, small)), ((true, 1), (true, 1)));
        // 0.33 SCU is rounding, also in a run closed before.
        b.record(&[sold(at + MINUTE, 1, "Everus Harbor Admin")]);
        assert_eq!(state(&b, id), (true, 0));
        b.sweep(at + 2 * HOUR);
        assert_eq!((state(&b, id), state(&b, small)), ((false, 0), (true, 1)));
    }
    #[test]
    fn older_salvage_finds_its_costs() {
        // Saved before salvage could take a fee, with the fee under no job.
        let mut b = Book::default();
        salvage(&mut b, T, 5);
        b.spend(Spend { job: None, ..fee(T + HOUR, 63_743, 0) });
        b.seen = T + 2 * HOUR;
        assert_eq!(b.since(T + 3 * HOUR), T + 3 * HOUR - REACH);
        assert_eq!(stages(&b, T + 3 * HOUR), ["refining 0"]);
        // Only once: "no job" is an answer from now on.
        b.spend(Spend { job: None, ..fee(T + HOUR, 63_743, 0) });
        b.claims.push(Claim { at: T, id: "x".into(), ship: None, done: true });
        assert_eq!(b.since(T + 3 * HOUR), T + 2 * HOUR);
        assert_eq!(stages(&b, T + 3 * HOUR), ["working 0"]);
        // Without a known order, a notice is still for the salvage, not for ore.
        b.record(&[ready(T + 4 * HOUR, "1 at Levski")]);
        assert_eq!(stages(&b, T + 4 * HOUR), ["collect 0"]);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn notices_refusals_and_other_goods() {
        let mut b = Book::default();
        // Mined while Dogleg was off: the notice opens the job.
        b.record(&[ready(T, "3 at Levski"), ready(T + 1, "1 at MIC-L1 Shallow Frontier Station")]);
        assert_eq!((b.jobs.len(), b.jobs[0].ready.len()), (1, 2));
        // A refused sale leaves no trace. A paid one stays.
        let mut b = Book::default();
        b.record(&[sale(T, "Gold", 5), told(T + 900, Kind::Refused, 0, 1, "", "")]);
        assert!(b.jobs.is_empty());
        b.record(&[sale(T + 2000, "Gold", 5)]);
        b.settle(T + 3000, 5, "Gold");
        assert!(b.jobs[0].sales[0].paid);
        // One rise of the balance pays one sale, however often it is offered.
        b.record(&[sale(T + 2500, "Gold", 5)]);
        b.settle(T + 3000, 5, "Gold");
        assert!(!b.jobs[0].sales[1].paid);
        b.take(b.jobs[0].sales[1].id);
        b.record(&[told(T + 3500, Kind::Refused, 0, 1, "", "")]);
        assert_eq!(b.jobs[0].sales.len(), 1);
        // Trade goods belong to no job, and salvage has its own.
        b.record(&[sale(T + 4000, "Party Favors", 5), sale(T + 5000, "Recycled Material Composite", 7)]);
        assert_eq!(b.jobs.len(), 2);
        assert_eq!(b.jobs[1].work, Work::Salvage);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn corrections() {
        let mut b = Book::default();
        b.record(&[raw(T), raw(T + 1), sale(T + HOUR, "Gold", 5), sale(T + HOUR + 1, "Iron", 7)]);
        let ids: Vec<u64> = b.jobs[0].sales.iter().map(|s| s.id).collect();
        // Nobody saw what the raw ore paid. Zero takes the sale away.
        b.edit(Edit::Amount { sale: ids[0], amount: 40 }, T).unwrap();
        b.edit(Edit::Amount { sale: ids[1], amount: 0 }, T).unwrap();
        assert!(b.edit(Edit::Amount { sale: ids[0], amount: -1 }, T).is_err());
        assert!(b.edit(Edit::Amount { sale: ids[2], amount: 9 }, T).is_err());
        assert_eq!(b.view(T)[0]["earned"], 52);
        let (job, first) = (b.jobs[0].id, ids[2]);
        b.spend(fee(T + 5, 900, job));
        b.spend(fee(T + 5, 800, job));
        assert_eq!(b.view(T)[0]["fees"], 800);
        assert!(b.unspend(T + 5) && !b.unspend(T + 5));
        b.edit(Edit::Move { sale: first, job: None }, T).unwrap();
        assert_eq!((b.jobs.len(), b.jobs[0].sales.len()), (2, 2));
        // Back again, and the job made for it is gone.
        b.edit(Edit::Move { sale: first, job: Some(job) }, T).unwrap();
        assert_eq!((b.jobs.len(), b.jobs[0].sales.len()), (1, 3));
        b.edit(Edit::Move { sale: first, job: Some(job) }, T).unwrap();
        assert!(b.edit(Edit::Move { sale: first, job: Some(99) }, T).is_err());
        assert_eq!(b.jobs[0].sales.len(), 3);
        // A closed job takes no more sales until it is opened again.
        b.edit(Edit::Done { job, kept: false }, T).unwrap();
        b.record(&[sale(T + HOUR + 2, "Tin", 1)]);
        assert_eq!(stages(&b, T + HOUR), ["selling 1", "done 52"]);
        b.edit(Edit::Reopen { job }, T).unwrap();
        b.spend(fee(T + 6, 10, job));
        b.edit(Edit::Delete { job }, T).unwrap();
        assert_eq!((b.jobs.len(), b.spent[0].job), (1, None));
    }
    #[test]
    fn reads_the_first_version() {
        let old = json!({"jobs":[{"id":1,"work":"Mining","start":T,"worked":0,"done":null,"sales":[],
            "orders":[{"id":2,"at":T,"place":"Levski","fee":300,"ready":T+HOUR}]},
            {"id":4,"work":"Mining","start":T+DAY,"worked":0,"done":null,"sales":[],"orders":[{"id":3,"at":T+DAY,"place":"Levski Refinery OreSales","fee":null,"ready":null}]}],
            "next":4,"seen":T+DAY,"edge":[]});
        let mut b: Book = serde_json::from_value(old).unwrap();
        assert!(b.upgrade() && !b.upgrade());
        b.settle(T + DAY + 1000, 937, "Raw ore");
        assert_eq!(stages(&b, T + DAY), ["collect 937"]);
        assert_eq!(b.view(T)[0]["fees"], 300);
        assert!(!serde_json::to_string(&b).unwrap().contains("orders"));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn ships_behind_the_money() {
        let mut b = Book::default();
        mine(&mut b, T, 5);
        assert!(b.jobs[0].ship.is_none());
        let craft = |c: &str| Craft { class: c.into(), ship: c.into() };
        // An older job finds its ship in the flights, a new one in the seat.
        b.recall(|at| (at < T).then(|| craft("A")));
        assert!(b.jobs[0].ship.is_none());
        b.recall(|at| (at > T).then(|| craft("A")));
        b.record(&[sale(T + DAY, "Gold", 5)]);
        b.fly("B", "B", T);
        mine(&mut b, T + 2 * DAY, 5);
        assert_eq!((&b.jobs[0].ship, &b.jobs[1].ship), (&Some(craft("A")), &Some(craft("B"))));
        // The same payouts again add nothing. Two alike at once are two.
        let row = || (T, 500, "Contracts", "Haul".to_owned(), Some(craft("B")));
        b.pay(vec![row(), row()]);
        b.pay(vec![row(), row(), (T + 1, 500, "Contracts", "Haul".into(), None)]);
        assert_eq!(b.takes.len(), 3);
        let id = b.takes[2].id;
        assert!(b.assign(None, Some(id), craft("A")) && b.takes[2].picked);
        assert!(b.assign(Some(b.jobs[0].id), None, craft("")));
        assert!(!b.assign(None, None, craft("A")) && !b.assign(Some(99), None, craft("A")));
        // "No ship" is an answer, so nothing fills it in again.
        b.recall(|_| Some(craft("A")));
        assert_eq!(b.jobs[0].ship, Some(craft("")));
        b.pay(vec![(T + 366 * DAY, 1, "Contracts", String::new(), None)]);
        assert_eq!(b.takes.len(), 1);
    }
    #[test]
    fn claims_find_their_ship() {
        let mut b = Book::default();
        let claim = |at: i64, id: &str| told(at, Kind::Claim, 0, 1, id, "");
        let ship = |b: &Book, at: i64| b.claim(at).and_then(|c| c.ship.clone()).map(|c| c.class);
        b.fly("OLD", "Old", T);
        b.record(&[claim(T + 1000, "one"), claim(T + 1000, "one")]);
        assert_eq!((b.claims.len(), ship(&b, T + 1500)), (1, None));
        assert!(b.claim(T + 60_000).is_none() && b.claimed().is_empty());
        b.fly("A", "A", T + MINUTE);
        assert_eq!((ship(&b, T + 1500).unwrap().as_str(), b.claimed().len()), ("A", 1));
        b.close_claim(T + 1000);
        assert!(b.claimed().is_empty());
        // Two claims before boarding stay open, and so does one never flown.
        b.record(&[claim(T + HOUR, "two"), claim(T + HOUR + MINUTE, "three")]);
        b.fly("B", "B", T + HOUR + 2 * MINUTE);
        assert_eq!((ship(&b, T + HOUR), ship(&b, T + HOUR + MINUTE)), (None, None));
        b.fly("B", "B", T + DAY);
        assert_eq!(ship(&b, T + HOUR), None);
        // The id names a known ship at once. Boarding it says nothing about another.
        b.record(&[claim(T + 2 * DAY, "one"), claim(T + 2 * DAY + MINUTE, "four")]);
        assert_eq!(ship(&b, T + 2 * DAY).unwrap(), "A");
        b.fly("A", "A", T + 2 * DAY + 2 * MINUTE);
        assert_eq!(ship(&b, T + 2 * DAY + MINUTE), None);
        // The game's log can come again after a restart, with nothing lost.
        let text = serde_json::to_string(&b).unwrap();
        let mut b: Book = serde_json::from_str(&text).unwrap();
        b.record(&[claim(T + 1000, "one")]);
        assert_eq!((b.claims.len(), b.since(T + 3 * DAY)), (5, T + 3 * DAY - REACH));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn sample_jobs() {
        let b = sample(T);
        assert_eq!(stages(&b, T), ["refining 0", "confirm 0", "confirm 142089", "selling 1560000"]);
        assert_eq!((&b.view(T)[0]["fees"], &b.view(T)[2]["fees"]), (&json!(31_300), &json!(8400)));
    }
}
