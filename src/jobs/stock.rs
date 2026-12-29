//! Where the goods of mining and salvage runs are: at the refinery, in storage
//! or on a ship. The game log tells of none of these moves, so the player says
//! each with one press. Sales take goods away by themselves, pressed or not.
use super::*;

/// Goods in one place. They stay together until the player moves a part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lot {
    id: u64,
    /// The refinery order they are from. None is what the player had before.
    batch: Option<u64>,
    goods: Vec<Good>,
    /// Where they are stored, or were loaded.
    place: String,
    /// The ship they are on.
    pub(super) craft: Option<Craft>,
    at: i64,
}
/// The state before a sale or the player's last step.
#[derive(Clone)]
pub struct Before {
    at: i64,
    what: String,
    lots: Vec<Lot>,
    batches: Vec<Batch>,
    jobs: Vec<Flags>,
}
/// A job's id, hauling, done, kept and reopened.
type Flags = (u64, Option<(i64, i64)>, Option<i64>, bool, bool);

/// Where the player puts goods.
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Storage,
    Ship(Craft),
    /// Kept for something else, used or lost.
    Gone,
}
/// Less than one SCU is what the terminals round.
const CRUMB: u64 = 100;
/// The most SCU one line can be, in hundredths.
const LARGEST: u64 = 100_000_000;
const MOST_LOTS: usize = 200;
/// A second order in the same visit to the refinery is of the same run.
const VISIT: i64 = 2 * HOUR;

fn sum(goods: &[Good]) -> u64 {
    goods.iter().map(|g| g.amount).sum()
}
fn listed(goods: &[Good]) -> String {
    let scu = sum(goods) as f64 / 100.;
    match goods {
        [one] => format!("{scu} SCU of {}", one.name),
        _ => format!("{scu} SCU"),
    }
}
/// Take up to this much of one material out. What is left over is no crumb.
fn draw(goods: &mut Vec<Good>, name: &str, need: &mut u64) {
    for g in goods.iter_mut().filter(|g| g.name.eq_ignore_ascii_case(name)) {
        let part = g.amount.min(*need);
        g.amount -= part;
        *need -= part;
        if part > 0 && g.amount < CRUMB {
            g.amount = 0;
        }
    }
    goods.retain(|g| g.amount > 0);
}

impl Book {
    /// Books from before goods had a place: orders of finished runs left the
    /// refinery, and what was kept or not sold is in storage there.
    pub fn stow(&mut self) {
        if std::mem::replace(&mut self.stowed, true) {
            return;
        }
        self.dirty = true;
        // An order with an id already came after goods had a place.
        let mut old = vec![];
        for n in 0..self.batches.len() {
            if self.batches[n].id == 0 {
                self.batches[n].id = self.id();
                old.push(self.batches[n].id);
            }
        }
        for j in self.jobs.clone() {
            if j.done.is_none() && j.refined() == 0 {
                continue;
            }
            let mut gone: Vec<(String, u64)> = vec![];
            for s in j.sales.iter().filter(|s| !s.raw) {
                gone.push((s.label.clone(), s.scu.max(0) as u64 * 100));
            }
            let ids: Vec<u64> = self.of(j.id).iter().map(|b| b.id).filter(|id| old.contains(id)).collect();
            for id in ids {
                let Some(n) = self.batches.iter().position(|b| b.id == id) else { continue };
                self.batches[n].picked = true;
                let mut goods = self.batches[n].goods.clone();
                for (name, need) in &mut gone {
                    draw(&mut goods, name, need);
                }
                if !goods.is_empty() && (j.done.is_none() || j.kept) {
                    let (place, at) = (self.batches[n].place.clone(), self.batches[n].due);
                    let lot = Lot { id: self.id(), batch: Some(id), goods, place, craft: None, at };
                    self.lots.push(lot);
                }
            }
        }
    }
    fn before(&self, at: i64, what: String) -> Before {
        let jobs = self.jobs.iter().map(|j| (j.id, j.hauling, j.done, j.kept, j.reopened)).collect();
        Before { at, what, lots: self.lots.clone(), batches: self.batches.clone(), jobs }
    }
    fn restore(&mut self, old: Before) {
        (self.lots, self.batches) = (old.lots, old.batches);
        for (id, hauling, done, kept, reopened) in old.jobs {
            if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                (j.hauling, j.done, j.kept, j.reopened) = (hauling, done, kept, reopened);
            }
        }
        self.dirty = true;
    }
    /// The run an order is from.
    fn run(&self, batch: u64) -> Option<u64> {
        let b = self.batches.iter().find(|b| b.id == batch)?;
        self.spent.iter().find(|s| Some(s.at) == b.fee).and_then(|s| s.job).or(b.job)
    }
    /// Lots of a run, in storage and on a ship.
    fn held(&self, job: u64) -> impl Iterator<Item = &Lot> {
        self.lots.iter().filter(move |l| l.batch.and_then(|b| self.run(b)) == Some(job))
    }
    pub(super) fn stored(&self, job: u64) -> bool {
        self.held(job).next().is_some()
    }
    /// The ship that has goods of this run on board.
    pub(super) fn aboard(&self, job: u64) -> Option<&Craft> {
        self.held(job).find_map(|l| l.craft.as_ref())
    }
    /// The latest run that already had an order in this visit to the refinery.
    pub(super) fn visited(&self, at: i64) -> Option<u64> {
        let last = self.jobs.iter().filter(|j| j.worked > 0 && j.start <= at).max_by_key(|j| j.start)?;
        let near = ordered(&self.spent, last.id).is_some_and(|o| (at - o).abs() <= VISIT);
        (last.done.is_none() && near).then_some(last.id)
    }
    /// Goods of a run came on board, or none are there any more.
    fn follow(&mut self, batch: Option<u64>, at: i64) {
        let Some(job) = batch.and_then(|b| self.run(b)) else { return };
        let (aboard, held, clock) = (self.aboard(job).is_some(), self.stored(job), self.clock);
        let waits = self.of(job).iter().any(|b| !b.picked);
        let Some(j) = self.jobs.iter_mut().find(|j| j.id == job) else { return };
        if aboard {
            if j.hauling.is_none_or(|h| h.0 <= j.refined()) {
                j.hauling = Some((at, clock));
            }
            // It was closed too early: its goods are going to be sold.
            if j.done.take().is_some() {
                (j.kept, j.reopened) = (false, false);
            }
        } else {
            j.hauling = None;
            if !held && !waits && j.done.is_none() {
                (j.done, j.kept) = (Some(at), true);
            }
        }
    }
    /// The player collected an order, straight into storage or a ship.
    pub fn collect(&mut self, order: u64, to: To, at: i64) -> Result<(), StatusCode> {
        let n = self.batches.iter().position(|b| b.id == order && !b.picked).ok_or(StatusCode::NOT_FOUND)?;
        let old = self.before(at, format!("Picked up {}", listed(&self.batches[n].goods)));
        self.batches[n].picked = true;
        let (goods, place) = (self.batches[n].goods.clone(), self.batches[n].place.clone());
        let lot = Lot { id: self.id(), batch: Some(order), goods, place, craft: None, at };
        let id = lot.id;
        self.lots.push(lot);
        if to != To::Storage {
            self.shift(id, to, None, at)?;
        }
        self.undo = Some(old);
        self.dirty = true;
        Ok(())
    }
    /// The player moved goods, or a part of one material.
    pub fn shift(&mut self, lot: u64, to: To, part: Option<u64>, at: i64) -> Result<(), StatusCode> {
        let n = self.lots.iter().position(|l| l.id == lot).ok_or(StatusCode::NOT_FOUND)?;
        let all = sum(&self.lots[n].goods);
        let part = part.filter(|p| *p != all);
        if part.is_some_and(|p| p == 0 || p > all || self.lots[n].goods.len() != 1) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let mut moved = self.lots[n].clone();
        if let Some(p) = part {
            moved.goods[0].amount = p;
        }
        let what = listed(&moved.goods);
        let what = match &to {
            To::Storage => format!("Unloaded {what} into storage"),
            To::Ship(c) => format!("Loaded {what} on the {}", c.ship),
            To::Gone => format!("Took {what} off the list"),
        };
        let old = self.before(at, what);
        if part.is_some() {
            self.lots[n].goods[0].amount -= moved.goods[0].amount;
            moved.id = self.id();
        } else {
            self.lots.remove(n);
        }
        let batch = moved.batch;
        moved.at = at;
        match to {
            To::Storage => moved.craft = None,
            To::Ship(craft) => moved.craft = Some(craft),
            To::Gone => moved.goods.clear(),
        }
        if !moved.goods.is_empty() {
            self.place(moved);
        }
        self.follow(batch, at);
        self.undo = Some(old);
        self.dirty = true;
        Ok(())
    }
    /// Parts of one order that meet again are one lot, and so are supplies.
    fn place(&mut self, new: Lot) {
        let same = |l: &&mut Lot| {
            let craft = |l: &Lot| l.craft.as_ref().map(|c| c.class.clone());
            l.batch == new.batch && l.place == new.place && craft(l) == craft(&new) && l.goods.len() == 1 && new.goods.len() == 1 && l.goods[0].name == new.goods[0].name
        };
        if let Some(l) = self.lots.iter_mut().find(same) {
            l.goods[0].amount += new.goods[0].amount;
            l.at = new.at;
        } else {
            self.lots.push(new);
        }
    }
    /// Goods the player had already, from no order Dogleg knows.
    pub fn add(&mut self, name: &str, amount: u64, place: &str, to: To, at: i64) -> Result<(), StatusCode> {
        let (name, place) = (name.trim(), place.trim());
        let fits = |s: &str| !s.is_empty() && s.chars().count() <= 80;
        if !fits(name) || !fits(place) || !(1..=LARGEST).contains(&amount) || self.lots.len() >= MOST_LOTS || to == To::Gone {
            return Err(StatusCode::BAD_REQUEST);
        }
        let goods = vec![Good { name: name.into(), quality: None, amount }];
        let old = self.before(at, format!("Added {}", listed(&goods)));
        let craft = if let To::Ship(c) = to { Some(c) } else { None };
        let lot = Lot { id: self.id(), batch: None, goods, place: place.into(), craft, at };
        self.lots.push(lot);
        self.undo = Some(old);
        self.dirty = true;
        Ok(())
    }
    /// What an order gives that nobody looked at while it ran, by its payment.
    pub fn typed(&mut self, fee: i64, name: &str, amount: u64, left: i64, at: i64) -> Result<(), StatusCode> {
        let paid = self.spent.iter().any(|s| s.at == fee && s.used == Use::Refinery);
        if !paid || self.batches.iter().any(|b| b.fee == Some(fee)) {
            return Err(StatusCode::NOT_FOUND);
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 || !(1..=LARGEST).contains(&amount) || !(0..=30 * DAY).contains(&left) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let goods = vec![Good { name: name.into(), quality: None, amount }];
        let old = self.before(at, format!("Entered an order of {}", listed(&goods)));
        // Orders are placed at the refinery the others are at, as far as is known.
        let place = self.batches.last().map_or("Refinery".into(), |b| b.place.clone());
        let id = self.id();
        self.batches.push(Batch { id, place, goods, due: at + left, seen: at, whole: true, fee: Some(fee), typed: true, ..Default::default() });
        self.undo = Some(old);
        self.dirty = true;
        Ok(())
    }
    /// The run an order is from, as the player says it.
    pub fn from_run(&mut self, order: u64, job: Option<u64>, at: i64) -> Result<(), StatusCode> {
        if job.is_some_and(|id| !self.has(id)) {
            return Err(StatusCode::NOT_FOUND);
        }
        let n = self.batches.iter().position(|b| b.id == order).ok_or(StatusCode::NOT_FOUND)?;
        let fee = self.batches[n].fee;
        self.batches[n].job = job;
        for s in self.spent.iter_mut().filter(|s| Some(s.at) == fee && s.used == Use::Refinery) {
            s.job = job;
        }
        if self.lots.iter().any(|l| l.batch == Some(order) && l.craft.is_some()) {
            self.follow(Some(order), at);
        }
        self.undo = None;
        self.dirty = true;
        Ok(())
    }
    pub fn undo(&mut self) -> Result<(), StatusCode> {
        let old = self.undo.take().ok_or(StatusCode::NOT_FOUND)?;
        self.restore(old);
        Ok(())
    }
    /// A sale takes goods away: away from the refinery out of the ship first, at
    /// home out of storage. A step nobody pressed is made up for here.
    pub(super) fn drain(&mut self, e: &Event) {
        let mut need = e.count.max(0) as u64 * 100;
        let has = |goods: &[Good]| goods.iter().any(|g| g.name.eq_ignore_ascii_case(&e.label));
        if need == 0 || !self.lots.iter().any(|l| has(&l.goods)) && !self.batches.iter().any(|b| !b.picked && has(&b.goods)) {
            return;
        }
        let old = self.before(e.at, String::new());
        self.sold.push(old);
        if self.sold.len() > 5 {
            self.sold.remove(0);
        }
        // Going back past a sale would bring sold goods back.
        self.undo = None;
        let mut list: Vec<(u8, i64, u64)> = vec![];
        for l in self.lots.iter().filter(|l| l.at <= e.at + 10 * MINUTE) {
            let rank = match (l.craft.is_some(), at_place(&l.place, &e.place)) {
                (false, true) => 0,
                (true, _) => 1,
                (false, false) => 3,
            };
            list.push((rank, l.at, l.id));
        }
        list.sort_unstable();
        let late = list.iter().position(|l| l.0 == 3).unwrap_or(list.len());
        let mut ready: Vec<(i64, u64)> = self.batches.iter().filter(|b| !b.picked && b.due <= e.at + 10 * MINUTE && has(&b.goods)).map(|b| (b.due, b.id)).collect();
        ready.sort_unstable();
        let rest = list.split_off(late);
        for (.., id) in list {
            self.tap(id, &e.label, &mut need);
        }
        for (_, order) in ready {
            if need < CRUMB {
                break;
            }
            let Some(n) = self.batches.iter().position(|b| b.id == order) else { continue };
            self.batches[n].picked = true;
            let (goods, place) = (self.batches[n].goods.clone(), self.batches[n].place.clone());
            let id = self.id();
            self.lots.push(Lot { id, batch: Some(order), goods, place, craft: None, at: e.at });
            self.tap(id, &e.label, &mut need);
        }
        for (.., id) in rest {
            self.tap(id, &e.label, &mut need);
        }
        self.dirty = true;
    }
    fn tap(&mut self, id: u64, name: &str, need: &mut u64) {
        if let Some(l) = self.lots.iter_mut().find(|l| l.id == id) {
            draw(&mut l.goods, name, need);
        }
        self.lots.retain(|l| !l.goods.is_empty());
    }
    /// The terminal turned a sale down, so its goods are still there.
    pub(super) fn refill(&mut self, at: i64) {
        if let Some(n) = self.sold.iter().position(|b| b.at == at) {
            let old = self.sold.split_off(n).remove(0);
            (self.lots, self.batches) = (old.lots, old.batches);
        }
    }
    /// Everything not sold, by where it is. And what a run gives on average, by
    /// the latest run with a known yield and others of the same ship.
    pub fn stock(&self, at: i64) -> Value {
        let run = |id: Option<u64>| {
            let j = self.jobs.iter().find(|j| Some(j.id) == id);
            j.map(|j| json!({"id":j.id,"work":j.work,"start":j.start}))
        };
        let own = |j: &Job| j.done.is_none() || self.stored(j.id);
        let recent = |b: &&Batch| !b.picked && (at - b.due < KEEP / 12 || self.run(b.id).is_some_and(|id| self.jobs.iter().any(|j| j.id == id && own(j))));
        let mut orders: Vec<&Batch> = self.batches.iter().filter(recent).collect();
        orders.sort_by_key(|b| b.due);
        let orders: Vec<Value> = orders.iter().map(|b| json!({"id":b.id,"place":b.place,"goods":b.goods,"amount":sum(&b.goods),
            "due":b.due,"ready":b.due <= at,"whole":b.whole,"run":run(self.run(b.id))})).collect();
        let lots = |aboard: bool| -> Vec<Value> {
            let list = self.lots.iter().filter(|l| l.craft.is_some() == aboard);
            list.map(|l| json!({"id":l.id,"place":l.place,"goods":l.goods,"amount":sum(&l.goods),"at":l.at,
                "craft":l.craft,"run":run(l.batch.and_then(|b| self.run(b))),"order":l.batch})).collect()
        };
        // Paid orders nobody looked at, while nothing of their run was sold.
        let fees = self.spent.iter().filter(|s| s.used == Use::Refinery && !self.batches.iter().any(|b| b.fee == Some(s.at)));
        let blind = |s: &&Spend| match self.jobs.iter().find(|j| Some(j.id) == s.job) {
            Some(j) => j.done.is_none() && j.refined() == 0,
            None => at - s.at < 2 * DAY,
        };
        let unread: Vec<Value> = fees.filter(blind).map(|s| json!({"fee":s.at,"paid":s.amount,"run":run(s.job)})).collect();
        // Runs whose goods did not reach a refinery yet.
        let raw: Vec<Value> = self.jobs.iter().filter(|j| j.worked > 0 && j.out(&self.spent) && self.of(j.id).is_empty()).filter_map(|j| run(Some(j.id))).collect();
        let runs = self.jobs.iter().rev().filter(|j| j.worked > 0 && (j.done.is_none() || at - j.start < 14 * DAY));
        let runs: Vec<Value> = runs.filter_map(|j| run(Some(j.id))).collect();
        json!({"orders":orders,"unread":unread,"raw":raw,"storage":lots(false),"aboard":lots(true),"runs":runs,
            "yields":self.yields(),"undo":self.undo.as_ref().filter(|u| at - u.at < HOUR).map(|u| &u.what)})
    }
    fn yields(&self) -> Value {
        let known = |j: &&Job| j.worked > 0 && j.ship.is_some() && j.whole(&self.spent, &self.of(j.id));
        let last = self.jobs.iter().filter(known).max_by_key(|j| j.start);
        let yields = last.map(|last| {
            let same = self.jobs.iter().filter(known).filter(|j| j.work == last.work && j.ship.as_ref().map(|s| &s.class) == last.ship.as_ref().map(|s| &s.class));
            let each: Vec<u64> = same.rev().take(YIELDS).map(|j| self.of(j.id).iter().map(|b| sum(&b.goods)).sum()).collect();
            json!({"ship":last.ship.as_ref().map(|s| &s.ship),"runs":each.len(),"amount":each.iter().sum::<u64>() / each.len() as u64})
        });
        json!(yields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: i64 = 1_800_000_000_000;
    fn good(amount: u64) -> Vec<Good> {
        vec![Good { name: "Construction Materials".into(), quality: None, amount }]
    }
    fn c2() -> To {
        To::Ship(Craft { class: "CRUS_Starlifter_C2".into(), ship: "C2".into() })
    }
    /// A salvage run at `from` with these orders, all paid in one visit.
    fn run(b: &mut Book, from: i64, amounts: &[u64]) -> u64 {
        b.fly("R", "Reclaimer", from);
        for n in 0..=600 {
            b.beat(Some(Work::Salvage), from + n * 1000);
        }
        b.beat(None, from);
        let id = b.jobs.last().unwrap().id;
        for (n, amount) in amounts.iter().enumerate() {
            let at = from + HOUR + n as i64 * 25 * MINUTE;
            let job = b.unrefined(at);
            assert_eq!(job, Some(id));
            b.spend(Spend { at, amount: 60_000, used: Use::Refinery, what: "Refinery fee".into(), ship: String::new(), class: String::new(), job, guess: true });
            b.refining(Batch { place: "Levski".into(), goods: good(*amount), due: at + 3 * HOUR, start: Some(at), slack: MINUTE, seen: at + MINUTE, whole: true, ..Default::default() });
        }
        id
    }
    fn sold(at: i64, scu: i64, place: &str) -> Event {
        told(at, Kind::Cargo, scu * 12_000, scu, "Construction Materials", place)
    }
    fn amounts(v: &Value) -> Vec<u64> {
        v.as_array().unwrap().iter().map(|l| l["amount"].as_u64().unwrap()).collect()
    }
    fn stage(b: &Book, id: u64, at: i64) -> String {
        let v = b.view(at);
        v.as_array().unwrap().iter().find(|j| j["id"] == id).unwrap()["stage"].as_str().unwrap().into()
    }
    /// The owner's load of 28 Dec: supplies from before, a run that was closed
    /// as kept, and two orders of a second run.
    #[test]
    fn from_the_refinery_to_the_sale() {
        let mut b = Book { salvage: true, ..Default::default() };
        let one = run(&mut b, T, &[21_513]);
        b.edit(Edit::Done { job: one, kept: true }, T + 10 * HOUR).unwrap();
        let two = run(&mut b, T + DAY, &[3_110, 20_023]);
        assert_eq!(b.of(two).len(), 2);
        // As an older build saved it.
        (b.stowed, b.lots) = (false, vec![]);
        for x in &mut b.batches {
            x.id = 0;
        }
        let mut b: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        b.stow();
        b.stow();
        let at = T + DAY + 2 * HOUR;
        let v = b.stock(at);
        assert_eq!((amounts(&v["orders"]), amounts(&v["storage"]), amounts(&v["aboard"])), (vec![3_110, 20_023], vec![21_513], vec![]));
        assert_eq!(v["orders"][0]["ready"], false);
        // What was kept goes on board after all, and its run is open again.
        let lot = b.lots[0].id;
        b.shift(lot, c2(), None, at).unwrap();
        assert_eq!(stage(&b, one, at), "hauling");
        b.add("Construction Materials", 21_500, "Levski", c2(), at).unwrap();
        assert!(b.add(" ", 5, "Levski", To::Storage, at).is_err());
        // One press too many is taken back.
        b.shift(lot, To::Gone, None, at).unwrap();
        assert!(b.jobs[0].done.is_some() && b.stock(at)["undo"].is_string());
        b.undo().unwrap();
        assert!(b.jobs[0].done.is_none() && b.undo().is_err());
        assert_eq!(b.stock(at)["aboard"].as_array().unwrap().len(), 2);
        let at = T + 2 * DAY;
        assert_eq!(stage(&b, two, at), "collect");
        let ids: Vec<u64> = b.batches.iter().filter(|x| !x.picked).map(|x| x.id).collect();
        b.collect(ids[0], To::Storage, at).unwrap();
        assert!(b.collect(ids[0], To::Storage, at).is_err());
        b.collect(ids[1], To::Storage, at).unwrap();
        assert_eq!(stage(&b, two, at), "stored");
        // A part of one lot, and the rest after it.
        let lot = b.lots.last().unwrap().id;
        assert!(b.shift(lot, c2(), Some(20_024), at).is_err());
        b.shift(lot, c2(), Some(5_000), at).unwrap();
        b.shift(lot, c2(), Some(15_023), at).unwrap();
        let small = b.lots.iter().find(|l| l.craft.is_none()).unwrap().id;
        b.shift(small, c2(), None, at).unwrap();
        let v = b.stock(at);
        assert_eq!((amounts(&v["storage"]).len(), amounts(&v["aboard"]).iter().sum::<u64>(), amounts(&v["aboard"]).len()), (0, 66_146, 4));
        // Everything is sold elsewhere, one sale refused first.
        let away = "Everus Harbor Admin";
        b.record(&[sold(at + HOUR, 300, away), told(at + HOUR + 900, Kind::Refused, 0, 1, "", "")]);
        assert_eq!(amounts(&b.stock(at + HOUR)["aboard"]).iter().sum::<u64>(), 66_146);
        b.record(&[sold(at + 2 * HOUR, 300, away), sold(at + 3 * HOUR, 362, away)]);
        assert!(b.lots.is_empty() && b.batches.iter().all(|b| b.picked));
        assert_eq!(b.jobs.iter().flat_map(|j| &j.sales).map(|s| s.scu).sum::<i64>(), 662);
        b.sweep(at + 5 * HOUR);
        assert!([one, two].iter().all(|id| b.jobs.iter().any(|j| j.id == *id && j.done.is_some())));
    }
    #[test]
    fn steps_nobody_pressed() {
        let mut b = Book { salvage: true, stowed: true, ..Default::default() };
        run(&mut b, T, &[21_513]);
        b.add("Construction Materials", 5_000, "Orison", To::Storage, T).unwrap();
        // Sold while still "at the refinery" for Dogleg.
        b.record(&[sold(T + DAY, 100, "Everus Harbor Admin")]);
        let v = b.stock(T + DAY);
        assert_eq!((v["orders"].as_array().unwrap().len(), amounts(&v["storage"])), (0, vec![5_000, 11_513]));
    }
    #[test]
    fn orders_without_a_run_or_a_reading() {
        let mut b = Book { salvage: true, stowed: true, ..Default::default() };
        let id = run(&mut b, T, &[4_000]);
        let fee = T + 20 * HOUR;
        b.spend(Spend { at: fee, job: None, ..b.spent[0].clone() });
        let v = b.stock(fee + HOUR);
        assert_eq!((v["unread"][0]["fee"].as_i64(), &v["unread"][0]["run"]), (Some(fee), &Value::Null));
        b.typed(fee, "Construction Materials", 9_000, 2 * HOUR, fee + HOUR).unwrap();
        assert!(b.typed(fee, "Construction Materials", 9_000, 0, fee + HOUR).is_err());
        assert_eq!(b.stock(fee + HOUR)["unread"], json!([]));
        let order = b.batches[1].id;
        assert!(b.from_run(order, Some(999), fee).is_err());
        b.from_run(order, Some(id), fee).unwrap();
        assert_eq!((b.of(id).len(), b.loose(fee).len()), (2, 0));
        // Read later after all: one order, not two.
        b.refining(Batch { place: "Levski".into(), goods: good(9_010), due: fee + 4 * HOUR, start: Some(fee), slack: MINUTE, seen: fee + 2 * HOUR, whole: true, ..Default::default() });
        assert_eq!((b.batches.len(), b.of(id).len(), b.batches[1].goods[0].amount), (2, 2, 9_010));
    }
}
