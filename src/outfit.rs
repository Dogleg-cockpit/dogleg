//! The shopping list: missiles, guns and components for the ships the player
//! picks in Hangar. What a ship takes and is sold with comes from the game
//! files, through shops.json. The game tells nobody what is fitted now, so the
//! player says how many are wanted. What is in storage comes from the scan,
//! what was bought from the game's log, and where it is sold from the shop
//! list. Each purchase is noted as a cost of the ship it was for.
use crate::{
    App,
    control::Access,
    earnings::{self, Bought},
    inventory,
    jobs::Part,
    shops::{self, Item, Ship, Table, plain},
};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::{Mutex, MutexGuard};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
    time::Duration,
};

/// What the list covers, in the order the page shows it.
const SORTS: [&str; 12] = [
    "Missile",
    "GroundMissile",
    "Bomb",
    "WeaponGun",
    "Shield",
    "PowerPlant",
    "Cooler",
    "QuantumDrive",
    "JumpDrive",
    "Radar",
    "MissileLauncher",
    "BombLauncher",
];
/// Used up in a fight, so a full load of them is what a ship starts with.
const SPENT: [&str; 3] = ["Missile", "GroundMissile", "Bomb"];
const MOST: usize = 400;
const MOST_EACH: u32 = 999;
/// Purchases shown, the newest first.
const ROWS: usize = 60;

/// So many of one item for one ship.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Line {
    /// The ship's id in Hangar.
    ship: String,
    sort: String,
    size: i64,
    item: String,
    n: u32,
}
impl Line {
    fn is(&self, w: &Want) -> bool {
        self.ship == w.ship && self.sort == w.sort && self.size == w.size && self.item == w.item
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    /// When the list was begun. Purchases since then count for it.
    since: i64,
    /// The ships picked, by their ids in Hangar. One sold without missiles has
    /// no lines at first.
    ships: Vec<String>,
    lines: Vec<Line>,
    /// How many of an item were in storage when it came on the list. What is
    /// bought can turn up in a later scan, and must not count twice.
    had: BTreeMap<String, i64>,
    /// Whether what is in storage counts.
    own: bool,
}
impl Default for Book {
    fn default() -> Self {
        Self { since: 0, ships: vec![], lines: vec![], had: BTreeMap::new(), own: true }
    }
}
/// How much of one line is there already.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Got {
    bought: i64,
    stored: i64,
}
/// How a purchase was shared out: line and number.
type Shares = Vec<(usize, i64)>;

fn number(n: u32) -> i64 {
    i64::from(n)
}
/// Which lines each purchase and the stored items fill. A purchase goes to the
/// lines that name it, then, for missiles, to others of the same size, since a
/// shop often has another one.
fn settle(book: &Book, bought: &[Bought], own: &HashMap<String, i64>) -> (Vec<Got>, Vec<Shares>) {
    let mut got = vec![Got::default(); book.lines.len()];
    let mut shares = vec![];
    let mut sums: HashMap<String, i64> = HashMap::new();
    // First every purchase by name, or a stand-in could take a line's place.
    let mut left: Vec<i64> = vec![];
    for b in bought {
        let name = plain(&b.label);
        *sums.entry(name.clone()).or_default() += b.n;
        let (mut n, mut share) = (b.n, vec![]);
        for (at, line) in book.lines.iter().enumerate().filter(|(_, l)| plain(&l.item) == name) {
            let part = n.min(number(line.n) - got[at].bought);
            if part > 0 {
                got[at].bought += part;
                share.push((at, part));
                n -= part;
            }
        }
        shares.push(share);
        left.push(n);
    }
    for (at, line) in book.lines.iter().enumerate().filter(|_| book.own) {
        let name = plain(&line.item);
        let sum = sums.get(&name).copied().unwrap_or(0);
        let there = own.get(&name).copied().unwrap_or(0).max(book.had.get(&name).copied().unwrap_or(0) + sum) - sum;
        let used: i64 = book.lines[..at].iter().zip(&got).filter(|(l, _)| plain(&l.item) == name).map(|(_, g)| g.stored).sum();
        got[at].stored = (there - used).min(number(line.n) - got[at].bought).max(0);
    }
    for ((b, n), share) in bought.iter().zip(&mut left).zip(&mut shares) {
        let Some(item) = shops::item(&b.label).filter(|i| SPENT.contains(&i.sort.as_str())) else { continue };
        for (at, line) in book.lines.iter().enumerate() {
            let part = (*n).min(number(line.n) - got[at].bought - got[at].stored);
            if part > 0 && line.sort == item.sort && Some(line.size) == item.size {
                got[at].bought += part;
                match share.iter_mut().find(|s| s.0 == at) {
                    Some(s) => s.1 += part,
                    None => share.push((at, part)),
                }
                *n -= part;
            }
        }
    }
    (got, shares)
}
/// One purchase as a cost of the ships it was for. What no ship needed is a
/// spare. The parts always add up to what was paid.
fn split(b: &Bought, share: &Shares, craft: impl Fn(usize) -> Option<(String, String)>) -> Vec<Part> {
    let mut by: Vec<(String, String, i64)> = vec![];
    let mut spare = b.n;
    for (line, n) in share {
        let Some((class, ship)) = craft(*line) else { continue };
        spare -= n;
        match by.iter_mut().find(|p| p.0 == class) {
            Some(p) => p.2 += n,
            None => by.push((class, ship, *n)),
        }
    }
    if spare > 0 {
        by.push((String::new(), String::new(), spare));
    }
    let (mut n, mut paid) = (0, 0);
    by.into_iter()
        .map(|(class, ship, many)| {
            n += many;
            let upto = (i128::from(b.amount) * i128::from(n) / i128::from(b.n.max(1))) as i64;
            let amount = upto - paid;
            paid = upto;
            Part { at: b.at, n: many, amount, label: b.label.clone(), class, ship }
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Want {
    ship: String,
    sort: String,
    size: i64,
    item: String,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    /// Put a ship on the list with so many full loads of missiles. Zero is one
    /// load for a ship that is not on it yet, and changes nothing for others.
    Pick { ship: String, loads: u32 },
    Drop { ship: String },
    /// So many of an item for a ship. None takes the line away.
    Line { want: Want, n: u32 },
    /// Another item of the same kind and size.
    Swap { want: Want, to: String },
    /// Missiles that a place does not sell become others of their size there.
    Place { place: String },
    /// Whether what is in storage counts.
    Own { on: bool },
    /// The ship a purchase was for, by its class. A blank one is for none.
    Buy { at: i64, class: String },
    Clear,
    /// Purchases from this moment on count for the list, for things bought
    /// before it was made.
    Since { at: i64 },
}
pub struct Outfit {
    path: Option<String>,
    book: Mutex<Book>,
}
impl Outfit {
    pub fn open(mock: bool) -> Self {
        Self::at((!mock).then(|| ".local/outfit-live.json".to_owned()))
    }
    fn at(path: Option<String>) -> Self {
        let book = path.as_ref().map(crate::store::get).unwrap_or_default();
        Self { path, book: Mutex::new(book) }
    }
    fn lock(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap()
    }
    fn save(&self, held: &mut Book, next: Book) -> Result<(), StatusCode> {
        if let Some(path) = &self.path {
            let text = serde_json::to_vec(&next).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            crate::store::put(path, text).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        *held = next;
        Ok(())
    }
}

/// A ship of the player's, with what the game files say about it.
struct Hull {
    id: String,
    name: String,
    model: String,
    class: String,
    ship: Option<&'static Ship>,
    /// What is on its mounts, as far as the logs and the player say.
    load: Vec<(String, i64, String, u32)>,
}
fn fleet(app: &App) -> Vec<Hull> {
    let mut list: Vec<Hull> = app
        .hangar
        .mine()
        .into_iter()
        .map(|(id, name, model, class)| {
            let known = shops::ship(&class).or_else(|| shops::ship(&model));
            Hull { id, name, model, class, ship: known.map(|s| s.1), load: vec![] }
        })
        .collect();
    let classes = |h: &Hull| if h.class.is_empty() { shops::ship(&h.model).map_or("", |s| s.0).into() } else { h.class.clone() };
    let classes: Vec<String> = list.iter().map(classes).collect();
    for (hull, slots) in list.iter_mut().zip(app.fitted.all(classes.iter().map(String::as_str))) {
        hull.load = slots.into_iter().map(|s| (s.sort, s.size, s.name, s.n)).collect();
    }
    list.sort_by_key(|h| h.name.to_lowercase());
    list
}
fn stored(app: &App) -> HashMap<String, i64> {
    if app.feed.simulated {
        return HashMap::from([(plain("Ignite II Missile"), 2)]);
    }
    let mut own = HashMap::new();
    for i in inventory::owned(&app.inventory.view(&app.scan.found())) {
        *own.entry(plain(i["name"].as_str().unwrap_or_default())).or_default() += i["n"].as_i64().unwrap_or(0);
    }
    own
}
/// The missile sizes a ship can carry with other racks, besides what it takes
/// as it is sold.
fn takes(ship: &Ship, sort: &str, size: i64) -> bool {
    let racks = ship.takes.iter().filter_map(|t| t.strip_prefix("MissileLauncher:")?.parse::<i64>().ok()).max();
    ship.takes.contains(&format!("{sort}:{size}"))
        || sort == "Missile" && size >= 1 && racks.is_some_and(|most| size <= most)
}
fn suits(ship: &Ship, item: &Item) -> bool {
    shops::fits(ship, item) || item.sort == "Missile" && item.tags.is_empty() && item.size.is_some_and(|s| takes(ship, "Missile", s))
}
/// An item for sale, with its cheapest offer at each place.
struct Sold<'a> {
    item: &'static Item,
    offers: Vec<&'a shops::Offer>,
}
fn sold(table: &Table) -> BTreeMap<String, Sold<'_>> {
    let mut all: BTreeMap<String, Sold> = BTreeMap::new();
    for good in &table.goods {
        let Some(item) = shops::known(good).filter(|i| SORTS.contains(&i.sort.as_str())) else { continue };
        let row = all.entry(plain(&item.name)).or_insert_with(|| Sold { item, offers: vec![] });
        row.offers.extend(&good.offers);
    }
    for row in all.values_mut() {
        row.offers.sort_by_key(|o| (o.price, -o.at));
        let mut seen = BTreeSet::new();
        row.offers.retain(|o| seen.insert(o.place));
    }
    all
}
fn change(book: &mut Book, edit: &Edit, fleet: &[Hull], table: &Table) -> Result<(), StatusCode> {
    let craft = |id: &str| fleet.iter().find(|h| h.id == id).filter(|h| h.ship.is_some()).ok_or(StatusCode::NOT_FOUND);
    let hull = |id: &str| craft(id)?.ship.ok_or(StatusCode::NOT_FOUND);
    // Two lines for the same thing become one.
    let put = |book: &mut Book, line: Line| match book.lines.iter_mut().find(|l| {
        l.ship == line.ship && l.sort == line.sort && l.size == line.size && l.item == line.item
    }) {
        Some(l) => l.n = (l.n + line.n).min(MOST_EACH),
        None => book.lines.push(line),
    };
    // The item by its name, if it goes in such a mount of the ship.
    let fit = |ship: &Ship, sort: &str, size: i64, name: &str| {
        let sold_with = ship.load.iter().any(|l| l.0 == sort && l.1 == size && l.2 == name);
        let item = shops::item(name).filter(|i| i.name == name && i.sort == sort && i.size == Some(size));
        if SORTS.contains(&sort) && (sold_with || item.is_some_and(|i| suits(ship, i))) { Ok(()) } else { Err(StatusCode::BAD_REQUEST) }
    };
    match edit {
        Edit::Pick { ship, loads } => {
            if *loads > 20 {
                return Err(StatusCode::BAD_REQUEST);
            }
            let known = craft(ship)?;
            if !book.ships.contains(ship) {
                book.ships.push(ship.clone());
            } else if *loads == 0 {
                return Ok(());
            }
            book.lines.retain(|l| l.ship != *ship || !SPENT.contains(&l.sort.as_str()));
            for (sort, size, item, n) in known.load.iter().filter(|l| SPENT.contains(&l.0.as_str())) {
                let n = (n * (*loads).max(1)).min(MOST_EACH);
                book.lines.push(Line { ship: ship.clone(), sort: sort.clone(), size: *size, item: item.clone(), n });
            }
        }
        Edit::Drop { ship } => {
            book.ships.retain(|s| s != ship);
            book.lines.retain(|l| l.ship != *ship);
        }
        Edit::Line { want, n } => {
            if *n > MOST_EACH {
                return Err(StatusCode::BAD_REQUEST);
            }
            let at = book.lines.iter().position(|l| l.is(want));
            match (at, n) {
                (Some(at), 0) => {
                    book.lines.remove(at);
                }
                (Some(at), n) => book.lines[at].n = *n,
                (None, 0) => {}
                (None, n) => {
                    fit(hull(&want.ship)?, &want.sort, want.size, &want.item)?;
                    if !book.ships.contains(&want.ship) {
                        return Err(StatusCode::NOT_FOUND);
                    }
                    let (ship, sort, item) = (want.ship.clone(), want.sort.clone(), want.item.clone());
                    book.lines.push(Line { ship, sort, size: want.size, item, n: *n });
                }
            }
        }
        Edit::Swap { want, to } => {
            let at = book.lines.iter().position(|l| l.is(want)).ok_or(StatusCode::NOT_FOUND)?;
            fit(hull(&want.ship)?, &want.sort, want.size, to)?;
            let mut line = book.lines[at].clone();
            line.item = to.clone();
            // It keeps its place on the list, unless it joins another line.
            if book.lines.iter().any(|l| l.ship == line.ship && l.sort == line.sort && l.size == line.size && l.item == line.item) {
                if want.item != *to {
                    book.lines.remove(at);
                    put(book, line);
                }
            } else {
                book.lines[at] = line;
            }
        }
        Edit::Place { place } => {
            let at = table.places.iter().position(|p| format!("{}, {}", p.name, p.system) == *place).ok_or(StatusCode::NOT_FOUND)?;
            let sold = sold(table);
            let here = |s: &Sold| s.offers.iter().find(|o| o.place == at).map(|o| o.price);
            for line in std::mem::take(&mut book.lines) {
                let mut line = line;
                let has = sold.get(&plain(&line.item)).is_some_and(|s| here(s).is_some());
                if SPENT.contains(&line.sort.as_str()) && !has {
                    let seeks = shops::item(&line.item).and_then(|i| i.seeks.as_ref());
                    let others = sold.values().filter(|s| s.item.sort == line.sort && s.item.size == Some(line.size) && s.item.tags.is_empty());
                    // The same kind of seeker first, then the cheapest.
                    let best = others.filter_map(|s| Some((s.item.seeks.as_ref() != seeks, here(s)?, &s.item.name))).min();
                    if let Some((_, _, name)) = best {
                        line.item = name.clone();
                    }
                }
                put(book, line);
            }
        }
        Edit::Own { on } => book.own = *on,
        Edit::Clear => *book = Book { own: book.own, ..Book::default() },
        Edit::Since { at } => {
            if book.ships.is_empty() || *at <= 0 || *at >= book.since {
                return Err(StatusCode::BAD_REQUEST);
            }
            // What was in storage is worked out again without those purchases.
            (book.since, book.had) = (*at, BTreeMap::new());
        }
        Edit::Buy { .. } => {}
    }
    if book.lines.len() > MOST { Err(StatusCode::BAD_REQUEST) } else { Ok(()) }
}
/// After an edit: when the list began, and what was in storage by then.
fn note(book: &mut Book, now: i64, bought: &[Bought], own: &HashMap<String, i64>) {
    if book.ships.is_empty() {
        (book.since, book.had) = (0, BTreeMap::new());
        return;
    }
    if book.since == 0 {
        book.since = now;
    }
    let names: BTreeSet<String> = book.lines.iter().map(|l| plain(&l.item)).collect();
    for name in names {
        let new: i64 = bought.iter().filter(|b| b.at >= book.since && plain(&b.label) == name).map(|b| b.n).sum();
        let had = (own.get(&name).copied().unwrap_or(0) - new).max(0);
        book.had.entry(name).or_insert(had);
    }
}
/// Guns, missiles and components among the purchases.
fn parts(list: Vec<Bought>) -> Vec<Bought> {
    list.into_iter().filter(|b| shops::item(&b.label).is_some_and(|i| !matches!(i.kind.as_str(), "Storage box"))).collect()
}
fn craft(fleet: &[Hull], id: &str) -> Option<(String, String)> {
    fleet.iter().find(|h| h.id == id && !h.class.is_empty()).map(|h| (h.class.clone(), h.model.clone()))
}
/// Note what was bought for the list as a cost of its ships, once for each
/// purchase. After that the player's word counts.
fn file(app: &App) {
    let book = app.outfit.lock().clone();
    if book.lines.is_empty() {
        return;
    }
    let bought = parts(app.feed.earnings.purchases(book.since));
    let done: BTreeSet<i64> = app.feed.earnings.parts().iter().map(|p| p.at).collect();
    if bought.iter().all(|b| done.contains(&b.at)) {
        return;
    }
    let fleet = fleet(app);
    let (_, shares) = settle(&book, &bought, &stored(app));
    for (b, share) in bought.iter().zip(&shares).filter(|(b, s)| !done.contains(&b.at) && !s.is_empty()) {
        app.feed.earnings.part(b.at, split(b, share, |line| craft(&fleet, &book.lines[line].ship)));
    }
}

fn view(app: &App) -> Value {
    let (table, busy, failed) = shops::stock(app);
    let (fleet, own) = (fleet(app), stored(app));
    let book = app.outfit.lock().clone();
    let all = parts(app.feed.earnings.purchases(0));
    let new: Vec<Bought> = all.iter().filter(|b| book.since > 0 && b.at >= book.since).cloned().collect();
    let (got, _) = settle(&book, &new, &own);
    let filed = app.feed.earnings.parts();
    let picked: Vec<&Hull> = fleet.iter().filter(|h| book.ships.contains(&h.id)).collect();
    // Everything on sale that a picked ship takes, and what is on the list.
    let sold = sold(&table);
    let mut names: BTreeSet<String> = book.lines.iter().map(|l| plain(&l.item)).collect();
    names.extend(sold.iter().filter(|(_, s)| picked.iter().any(|h| h.ship.is_some_and(|x| suits(x, s.item)))).map(|(n, _)| n.clone()));
    let items: Vec<Value> = names
        .iter()
        .filter_map(|name| {
            let row = sold.get(name);
            let item = row.map(|r| r.item).or_else(|| shops::item(name))?;
            let offers = row.map_or(&[][..], |r| &r.offers);
            Some(json!({
                "name":item.name,"sort":item.sort,"kind":item.kind,"size":item.size,"grade":item.grade,"class":item.class,
                "seeks":item.seeks,"own":own.get(name).copied().unwrap_or(0),
                "ships":picked.iter().filter(|h| h.ship.is_some_and(|x| suits(x, item))).map(|h| &h.id).collect::<Vec<_>>(),
                "offers":offers.iter().map(|o| json!([o.place, o.shop, o.price, o.at])).collect::<Vec<_>>(),
            }))
        })
        .collect();
    json!({
        "at":table.at,"busy":busy,"failed":failed,"places":table.places,"since":book.since,"own":book.own,"sorts":SORTS,
        "ships":fleet.iter().map(|h| json!({
            "id":h.id,"name":h.name,"model":h.model,"class":h.class,"known":h.ship.is_some(),"picked":book.ships.contains(&h.id),
            "load":h.ship.map(|_| &h.load),
        })).collect::<Vec<_>>(),
        // A ship removed from Hangar takes its lines off the page with it.
        "lines":book.lines.iter().zip(&got).filter(|(l, _)| fleet.iter().any(|h| h.id == l.ship)).map(|(l, g)| json!({
            "ship":l.ship,"sort":l.sort,"size":l.size,"item":l.item,"n":l.n,"bought":g.bought,"stored":g.stored,
            "left":number(l.n) - g.bought - g.stored,
        })).collect::<Vec<_>>(),
        "items":items,
        "bought":all.iter().rev().take(ROWS).map(|b| json!({
            "at":b.at,"n":b.n,"amount":b.amount,"label":b.label,"place":b.place,
            "parts":filed.iter().filter(|p| p.at == b.at)
                .map(|p| json!({"class":p.class,"ship":p.ship,"n":p.n,"amount":p.amount})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "models":app.hangar.models(),
    })
}
fn answer(app: &App, seen: Option<&str>) -> Response {
    let mut view = view(app);
    let mark = crate::fixed::mark(&view);
    if seen == Some(&mark) {
        return StatusCode::NO_CONTENT.into_response();
    }
    view["mark"] = mark.into();
    view["now"] = earnings::now().into();
    Json(view).into_response()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    seen: Option<String>,
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(ask): Query<Ask>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    shops::refresh(&app);
    let work = move || {
        file(&app);
        answer(&app, ask.seen.as_deref())
    };
    tokio::task::spawn_blocking(work).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
fn apply(app: &App, edit: &Edit) -> Result<(), StatusCode> {
    if let Edit::Buy { at, class } = edit {
        let bought = parts(app.feed.earnings.purchases(*at));
        let b = bought.iter().find(|b| b.at == *at).ok_or(StatusCode::NOT_FOUND)?;
        let ship = match app.hangar.models().into_iter().find(|(_, c)| c == class) {
            Some((model, _)) => model,
            None if class.is_empty() => String::new(),
            None => return Err(StatusCode::BAD_REQUEST),
        };
        let part = Part { at: b.at, n: b.n, amount: b.amount, label: b.label.clone(), class: class.clone(), ship };
        app.feed.earnings.part(b.at, vec![part]);
        return app.feed.earnings.save().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }
    // What was bought for the list as it is goes to its ships before it changes.
    file(app);
    let (fleet, own, table) = (fleet(app), stored(app), shops::stock(app).0);
    let mut held = app.outfit.lock();
    let mut next = held.clone();
    change(&mut next, edit, &fleet, &table)?;
    let bought = if next.since > 0 { app.feed.earnings.purchases(next.since) } else { vec![] };
    note(&mut next, earnings::now(), &bought, &own);
    app.outfit.save(&mut held, next)?;
    drop(held);
    if matches!(edit, Edit::Since { .. }) {
        file(app);
        return app.feed.earnings.save().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }
    Ok(())
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let work = move || apply(&app, &edit).map(|()| answer(&app, None));
    tokio::task::spawn_blocking(work).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
}
/// Purchases find their ship while no page is open, too.
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let app = app.clone();
            let _ = tokio::task::spawn_blocking(move || file(&app)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hull(id: &str, class: &str) -> Hull {
        let ship = shops::ship(class).map(|s| s.1);
        Hull { id: id.into(), name: id.into(), model: id.into(), class: class.into(), ship, load: ship.map(|s| s.load.clone()).unwrap_or_default() }
    }
    fn trip() -> Vec<Hull> {
        [("corsair", "DRAK_Corsair"), ("clipper", "DRAK_Clipper_Collector_Military"), ("cutter", "DRAK_Cutter"), ("arrow", "ANVL_Arrow")]
            .map(|(id, class)| hull(id, class))
            .into()
    }
    fn buy(at: i64, n: i64, amount: i64, label: &str) -> Bought {
        Bought { at, n, amount, label: label.into(), place: "Demo".into() }
    }
    fn want(ship: &str, sort: &str, size: i64, item: &str) -> Want {
        Want { ship: ship.into(), sort: sort.into(), size, item: item.into() }
    }
    fn pick(book: &mut Book, ship: &str, loads: u32) {
        change(book, &Edit::Pick { ship: ship.into(), loads }, &trip(), &Table::default()).unwrap();
    }
    fn of(book: &Book, size: i64) -> u32 {
        book.lines.iter().filter(|l| l.size == size).map(|l| l.n).sum()
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn counts_the_owners_four_ships() {
        let mut book = Book::default();
        for ship in ["corsair", "clipper", "cutter", "arrow"] {
            pick(&mut book, ship, 1);
        }
        assert_eq!((of(&book, 1), of(&book, 2), of(&book, 3)), (16, 10, 11));
        // Picked again for two loads, it replaces the one.
        pick(&mut book, "corsair", 2);
        assert_eq!(of(&book, 3), 19);
        change(&mut book, &Edit::Drop { ship: "corsair".into() }, &trip(), &Table::default()).unwrap();
        assert_eq!(of(&book, 3), 3);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn edits_check_what_fits() {
        let mut book = Book::default();
        pick(&mut book, "arrow", 1);
        let mut run = |edit| change(&mut book, &edit, &trip(), &Table::default());
        let line = |sort: &str, size, item: &str, n| Edit::Line { want: want("arrow", sort, size, item), n };
        assert_eq!(run(line("WeaponGun", 3, "CF-337 Panther Repeater", 2)), Ok(()));
        assert_eq!(run(line("WeaponGun", 5, "M7A Cannon", 1)), Err(StatusCode::BAD_REQUEST));
        assert_eq!(run(line("Missile", 2, "Ignite II-G Missile", 1)), Err(StatusCode::BAD_REQUEST));
        // Its racks are size 3, so another rack can hold these.
        assert_eq!(run(line("Missile", 3, "Arrester III Missile", 2)), Ok(()));
        assert_eq!(run(line("Missile", 4, "Raptor IV Missile", 2)), Err(StatusCode::BAD_REQUEST));
        // One missile for all of them joins the two lines.
        let swap = Edit::Swap { want: want("arrow", "Missile", 2, "Dominator II Missile"), to: "Ignite II Missile".into() };
        assert_eq!(run(swap), Ok(()));
        assert_eq!(run(line("WeaponGun", 3, "CF-337 Panther Repeater", 0)), Ok(()));
        let left: Vec<_> = book.lines.iter().map(|l| (l.item.as_str(), l.n)).collect();
        assert_eq!(left, [("Ignite II Missile", 6), ("Arrester III Missile", 2)]);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn purchases_fill_the_list_and_find_their_ships() {
        let mut book = Book::default();
        pick(&mut book, "corsair", 1);
        pick(&mut book, "clipper", 1);
        // Twelve of size 3 for eleven mounts, and a stand-in for a size 1.
        let bought = [buy(1, 12, 6601, "Arrester III Missile"), buy(2, 4, 800, "TaskForce I Missile"), buy(3, 1, 9, "Ignite II-G Missile")];
        let (got, shares) = settle(&book, &bought, &HashMap::new());
        let sum = |size| book.lines.iter().zip(&got).filter(|(l, _)| l.size == size).map(|(_, g)| g.bought).sum::<i64>();
        assert_eq!((sum(1), sum(2), sum(3)), (4, 0, 11));
        let ships = trip();
        let parts = split(&bought[0], &shares[0], |line| craft(&ships, &book.lines[line].ship));
        let all: Vec<_> = parts.iter().map(|p| (p.class.as_str(), p.n, p.amount)).collect();
        assert_eq!(all, [("DRAK_Corsair", 8, 4400), ("DRAK_Clipper_Collector_Military", 3, 1650), ("", 1, 551)]);
        // A missile for ground vehicles stands in for nothing.
        assert!(shares[2].is_empty());
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn storage_does_not_count_twice() {
        let mut book = Book::default();
        pick(&mut book, "corsair", 1);
        let name = plain("Arrester III Missile");
        let own = |n| HashMap::from([(name.clone(), n)]);
        note(&mut book, 10, &[], &own(3));
        let (since, had) = (book.since, book.had[&name]);
        assert_eq!((since, had), (10, 3));
        let sums = |bought: &[Bought], n| settle(&book, bought, &own(n)).0[0];
        assert_eq!(sums(&[], 3), Got { bought: 0, stored: 3 });
        let four = [buy(20, 4, 2200, "Arrester III Missile")];
        // Not scanned since, scanned since, and fitted to the ship since.
        for n in [3, 7, 0] {
            assert_eq!(sums(&four, n), Got { bought: 4, stored: 3 });
        }
        // Bought before the list was made, and scanned since.
        let mut late = Book { since: 30, ..book.clone() };
        change(&mut late, &Edit::Since { at: 20 }, &trip(), &Table::default()).unwrap();
        note(&mut late, 40, &four, &own(7));
        assert_eq!((late.since, late.had[&name]), (20, 3));
        assert_eq!(change(&mut late, &Edit::Since { at: 25 }, &trip(), &Table::default()), Err(StatusCode::BAD_REQUEST));
        book.own = false;
        assert_eq!(settle(&book, &four, &own(3)).0[0], Got { bought: 4, stored: 0 });
        change(&mut book, &Edit::Clear, &trip(), &Table::default()).unwrap();
        note(&mut book, 30, &four, &own(3));
        assert_eq!((book.since, book.had.len()), (0, 0));
    }
    /// The owner's own records, from a copy of `.local` in the current folder.
    #[test]
    #[ignore = "Needs a copy of the live records"]
    fn local_purchases() {
        for (id, _, model, class) in crate::hangar::Hangar::open(false).mine() {
            let ship = shops::ship(&class).or_else(|| shops::ship(&model));
            let load = ship.map(|s| s.1.load.iter().filter(|l| SPENT.contains(&l.0.as_str())).collect::<Vec<_>>());
            println!("ship {} | {model} | {class} | {:?} | {load:?}", id.len(), ship.map(|s| s.0));
        }
        let all = earnings::Ledger::open(false).purchases(0);
        println!("bought {} in all", all.len());
        for b in parts(all) {
            println!("bought {b:?}");
        }
    }
    #[test]
    #[ignore = "Downloads the real list"]
    fn real_trip() {
        let table = shops::real();
        let mut book = Book::default();
        for ship in ["corsair", "clipper", "cutter", "arrow"] {
            pick(&mut book, ship, 1);
        }
        change(&mut book, &Edit::Place { place: "Stanton Gateway, Nyx".into() }, &trip(), &table).unwrap();
        let sold = sold(&table);
        let at = table.places.iter().position(|p| p.name == "Stanton Gateway" && p.system == "Nyx").unwrap();
        let mut sum = 0;
        for l in &book.lines {
            let price = sold[&plain(&l.item)].offers.iter().find(|o| o.place == at).map(|o| o.price);
            println!("{} S{} {} x{} {price:?}", l.ship, l.size, l.item, l.n);
            sum += price.unwrap() * number(l.n);
        }
        println!("{sum}");
    }
}
