//! What each ship carries. A ship starts with the parts it is sold with, from
//! the game files. After that the game's log names every part that a saved
//! loadout takes out and puts in, and says when a ship was insured. It has
//! done so since the build of 18 December 2026, so a part swapped before that
//! is only known once it comes out. The player can set a part right by hand.
//! Reads the logs, and writes nothing to the game.
use crate::{App, control::Access, details, drivers, game, earnings, runs, shops};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

/// Raised when the old logs hold something new to read.
const READING: u32 = 2;
/// Old logs read in one go, so the newest count soon.
const BATCH: usize = 12;
/// 18 December 2026. No log before this names a saved loadout, but older ones
/// tell of claims and of ships that were bought.
const SINCE: i64 = 1_797_552_000_000;
const CHUNK: u64 = 4 * 1024 * 1024;
/// A claimed ship is called up within this time, by the log.
const CLAIMED: i64 = 45_000;
/// A ship saved this soon after a claim that named no hull is that one.
const NAMED: i64 = 15 * 60_000;
/// How long a reminder stays.
const REMIND: i64 = 120_000;
/// No player corrects more parts than this.
const MOST: usize = 500;
/// What a mount holds. The rest of a ship's items are left out.
const SORTS: [&str; 11] = [
    "WeaponGun", "Missile", "Bomb", "MissileLauncher", "BombLauncher", "Shield", "PowerPlant", "Cooler", "QuantumDrive",
    "JumpDrive", "Radar",
];

/// One mount, by the item it is on, and the class of what goes in or comes out.
type Port = (String, String);
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "lowercase")]
enum Ev {
    /// A loadout was saved.
    Save { at: i64, hull: String, out: Vec<Port>, put: Vec<Port> },
    Insured { at: i64, hull: String },
    /// Called up at a terminal.
    Called { at: i64, hull: String },
    /// Its controls were let go. Only this names the class of a hull.
    Helm { at: i64, hull: String, class: String },
    /// The ship keeps its entitlement when a claim gives it a new hull.
    Claim { at: i64, ship: String },
    /// How many ships the account has, by the terminal.
    Count { at: i64, n: u32 },
    /// A ship was bought in the game.
    Bought { at: i64, class: String, price: i64 },
}
impl Ev {
    fn at(&self) -> i64 {
        match self {
            Ev::Save { at, .. }
            | Ev::Insured { at, .. }
            | Ev::Called { at, .. }
            | Ev::Helm { at, .. }
            | Ev::Claim { at, .. }
            | Ev::Bought { at, .. }
            | Ev::Count { at, .. } => *at,
        }
    }
}
const WANTED: [&[u8]; 9] = [
    b" [Notice] <CEntityComponentShoppingProvider::SendStandardItemBuyRequest>",
    b" [Notice] <Loadout Save Entries>",
    b" [Notice] <TakeSnapshot request sent>",
    b" [Notice] <RmTokenResponseTakeSnapshot>",
    b" [Notice] <CEntityComponentShipListProvider::SetVehicleSpawningInformations>",
    b" [Notice] <Vehicle Control Flow>",
    b" [Notice] <Claim request sent>",
    b" [Notice] <VehicleListQuery> Fetching",
    b"    ",
];
fn between<'a>(row: &'a str, from: &str, to: &str) -> Option<&'a str> {
    Some(row.split_once(from)?.1.split_once(to)?.0)
}
fn number(s: &str) -> Option<String> {
    (!s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.to_owned())
}
#[derive(Default)]
struct Reader {
    events: Vec<Ev>,
    /// Requests to insure that have no answer yet, with their ship.
    asked: HashMap<String, String>,
    count: u32,
}
impl Reader {
    fn wants(row: &[u8]) -> bool {
        row.get(26..).is_some_and(|r| WANTED.iter().any(|w| r.starts_with(w)))
    }
    fn observe(&mut self, row: &str) {
        self.read(row);
    }
    fn read(&mut self, row: &str) -> Option<()> {
        let (at, rest) = (runs::stamp(row)?, row.get(26..)?);
        if let Some(line) = rest.strip_prefix("    ") {
            // "Attach EntityId[..], EntityClass[..], Parent[..], Port[..], ..." under a save.
            let line = line.trim_start();
            let class = between(line, "EntityClass[", "]")?;
            let port = format!("{}/{}", number(between(line, "Parent[", "]")?)?, between(line, "Port[", "]")?);
            let Ev::Save { at: saved, out, put, .. } = self.events.last_mut()? else { return None };
            if at - *saved > 5000 || port.len() > 120 || !crate::ship_models::valid(class) {
                return None;
            }
            match line.split(' ').next()? {
                "Attach" => put.push((port, class.into())),
                "Detach" => out.push((port, class.into())),
                _ => {}
            }
        } else if rest.contains("<Loadout Save Entries>") {
            let hull = number(between(rest, "loadout save of entity ", " ")?)?;
            self.events.push(Ev::Save { at, hull, out: vec![], put: vec![] });
        } else if rest.contains("<TakeSnapshot request sent>") {
            let hull = number(between(rest, "for vehicle [", "]")?)?;
            self.asked.insert(between(rest, "request [", "]")?.into(), hull);
        } else if rest.contains("<RmTokenResponseTakeSnapshot>") {
            let hull = self.asked.remove(between(rest, "response [", "]")?)?;
            if rest.contains("result: Success") {
                self.events.push(Ev::Insured { at, hull });
            }
        } else if rest.contains("SetVehicleSpawningInformations>") {
            self.events.push(Ev::Called { at, hull: number(between(rest, "VehicleEntityId: [", "]")?)? });
        } else if rest.contains("<Vehicle Control Flow>") {
            if !rest.contains(": Local client node [") {
                return None;
            }
            let (class, hull) = between(rest, "control token for '", "'")?.rsplit_once('_')?;
            let hull = number(hull)?;
            if crate::ship_models::valid(class) {
                self.events.push(Ev::Helm { at, hull, class: class.into() });
            }
        } else if rest.contains("<Claim request sent>") {
            let ship = between(rest, "for entitlement [", "]")?.rsplit(':').next()?;
            if ship.len() <= 64 {
                self.events.push(Ev::Claim { at, ship: ship.into() });
            }
        } else if rest.contains("SendStandardItemBuyRequest>") {
            let class = between(rest, "itemName[", "]").filter(|c| vehicle(c).is_some())?;
            let price = between(rest, "client_price[", "]")?.split('.').next()?.parse().ok()?;
            let n = between(rest, "quantity[", "]").and_then(|n| n.parse().ok()).unwrap_or(1).min(10);
            self.events.extend((0..n).map(|_| Ev::Bought { at, class: class.into(), price }));
        } else if let Some(n) = between(rest, "Retrieved ", " entitlements").and_then(|n| n.parse().ok())
            && n > 0
            && n != self.count
        {
            self.count = n;
            self.events.push(Ev::Count { at, n });
        }
        Some(())
    }
}
fn read(path: &Path) -> std::io::Result<Vec<Ev>> {
    let mut file = BufReader::with_capacity(1 << 20, fs::File::open(path)?);
    let (mut row, mut reader) = (vec![], Reader::default());
    loop {
        row.clear();
        if file.read_until(b'\n', &mut row)? == 0 {
            return Ok(reader.events);
        }
        if Reader::wants(&row) {
            reader.observe(String::from_utf8_lossy(&row).trim_end());
        }
    }
}

/// The name of a ship or vehicle, by its exact class.
fn vehicle(class: &str) -> Option<String> {
    let known = shops::ship(class).filter(|s| s.0.eq_ignore_ascii_case(class)).map(|s| s.1.name.clone());
    // The suits have no mounts, so the list of ships leaves them out.
    known.or_else(|| (class.starts_with("ARGO_ATLS")).then(|| class.replacen("ARGO", "Argo", 1).replace('_', " ")))
}
/// How a part is known.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    /// The ship is sold with it, and nothing says it was changed.
    Factory,
    /// A saved loadout put it in.
    Log,
    /// The player said so.
    You,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Slot {
    pub sort: String,
    pub size: i64,
    pub name: String,
    pub n: u32,
    pub how: How,
    /// When it went in.
    pub at: i64,
}
/// A part the player put right by hand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Fix {
    at: i64,
    class: String,
    sort: String,
    size: i64,
    from: String,
    to: String,
}
#[derive(Clone, Debug, Default)]
struct Ship {
    hull: String,
    slots: Vec<Slot>,
    /// What a claim brings back.
    kept: Vec<Slot>,
    /// What is on each mount the log has named, now and when last insured.
    now: BTreeMap<String, String>,
    base: BTreeMap<String, String>,
    saved: i64,
    insured: i64,
    /// Called up at a terminal last.
    called: i64,
    /// Which ship it is was worked out from a claim just before.
    guessed: bool,
}
/// The item a class of the game files is, where a mount takes it.
fn item(class: &str) -> Option<&'static shops::Item> {
    shops::item(details::named(class)?).filter(|i| SORTS.contains(&i.sort.as_str()))
}
fn factory(class: &str) -> Vec<Slot> {
    let class = class.trim_end_matches(LENT);
    let load = shops::ship(class).map(|s| s.1.load.as_slice()).unwrap_or_default();
    let of = |(sort, size, name, n): &(String, i64, String, u32)| Slot {
        sort: sort.clone(),
        size: *size,
        name: name.clone(),
        n: *n,
        how: How::Factory,
        at: 0,
    };
    load.iter().filter(|l| SORTS.contains(&l.0.as_str())).map(of).collect()
}
impl Ship {
    fn new(class: &str) -> Self {
        let slots = factory(class);
        Self { kept: slots.clone(), slots, ..Self::default() }
    }
    fn alike(&self, sort: &str, size: i64) -> impl Iterator<Item = (usize, &Slot)> {
        self.slots.iter().enumerate().filter(move |(_, s)| s.n > 0 && s.sort == sort && s.size == size)
    }
    /// Take one part off. When none of that name is known, it was changed
    /// before the log says so, and stood where the factory part is assumed.
    fn off(&mut self, item: &shops::Item) {
        let size = item.size.unwrap_or(0);
        let found = self.alike(&item.sort, size).find(|(_, s)| s.name == item.name).map(|s| s.0);
        let found = found.or_else(|| self.alike(&item.sort, size).find(|(_, s)| s.how == How::Factory).map(|s| s.0));
        if let Some(at) = found {
            self.slots[at].n -= 1;
        }
    }
    fn on(&mut self, item: &shops::Item, at: i64) {
        let size = item.size.unwrap_or(0);
        let same = |s: &&mut Slot| s.sort == item.sort && s.size == size && s.name == item.name && s.how == How::Log;
        match self.slots.iter_mut().find(same) {
            Some(s) => (s.n, s.at) = (s.n + 1, at),
            None => self.slots.push(Slot { sort: item.sort.clone(), size, name: item.name.clone(), n: 1, how: How::Log, at }),
        }
    }
    fn save(&mut self, class: &str, at: i64, out: &[Port], put: &[Port]) {
        for (port, class) in out {
            self.base.entry(port.clone()).or_insert_with(|| class.clone());
            self.now.insert(port.clone(), String::new());
            if let Some(item) = item(class) {
                self.off(item);
            }
        }
        for (port, what) in put {
            self.base.entry(port.clone()).or_default();
            let was = self.now.insert(port.clone(), what.clone());
            let Some(item) = item(what) else { continue };
            // A mount that stood empty, as after a missile was fired. What was
            // assumed or known to be on it is gone.
            let size = item.size.unwrap_or(0);
            let room: u32 = factory(class).iter().filter(|s| s.sort == item.sort && s.size == size).map(|s| s.n).sum();
            let held: u32 = self.alike(&item.sort, size).map(|(_, s)| s.n).sum();
            if held >= room.max(1) && !out.iter().any(|o| o.0 == *port) {
                let old = was.as_deref().and_then(self::item).map(|i| i.name.as_str());
                let pick = |f: &dyn Fn(&Slot) -> bool| self.alike(&item.sort, size).find(|(_, s)| f(s)).map(|s| s.0);
                let gone = pick(&|s| Some(s.name.as_str()) == old)
                    .or_else(|| pick(&|s| s.how == How::Factory))
                    .or_else(|| pick(&|s| s.name != item.name))
                    .or_else(|| pick(&|_| true));
                if let Some(gone) = gone {
                    self.slots[gone].n -= 1;
                }
            }
            self.on(item, at);
        }
        self.slots.retain(|s| s.n > 0);
        self.saved = at;
    }
    fn insure(&mut self, at: i64) {
        self.base = self.now.clone();
        self.kept = self.slots.clone();
        self.insured = at;
    }
    fn fix(&mut self, f: &Fix) {
        for list in [&mut self.slots, &mut self.kept] {
            for s in list.iter_mut().filter(|s| s.sort == f.sort && s.size == f.size && s.name == f.from) {
                (s.name, s.how, s.at) = (f.to.clone(), How::You, f.at);
            }
            // Two lines of the same part become one.
            let mut one: Vec<Slot> = vec![];
            for s in list.drain(..) {
                match one.iter_mut().find(|o| (&o.sort, o.size, &o.name) == (&s.sort, s.size, &s.name)) {
                    Some(o) => (o.n, o.how) = (o.n + s.n, if o.how == How::Factory { s.how } else { o.how }),
                    None => one.push(s),
                }
            }
            *list = one;
        }
    }
    /// Another hull is a claim, which brings back what was insured last.
    fn board(&mut self, hull: &str) {
        if self.hull == hull {
            return;
        }
        if !self.hull.is_empty() {
            self.slots = self.kept.clone();
            self.now.clear();
            self.base.clear();
            (self.saved, self.guessed) = (0, false);
        }
        self.hull = hull.into();
    }
    /// Mounts that hold something else than when the ship was last insured.
    fn open(&self) -> Vec<(&str, &str)> {
        let was = |port: &String| self.base.get(port).map(String::as_str).unwrap_or_default();
        self.now.iter().filter(|(port, now)| was(port) != now.as_str()).map(|(port, now)| (was(port), now.as_str())).collect()
    }
}
/// Behind the class of a ship that is lent.
const LENT: &str = "#lent";
/// Ships bought in the game have an id made of that moment, which is version 7.
/// Pledges and the ship a subscriber gets for a month do not. Beside one that
/// was bought, another of the same kind is taken to be the month's.
fn pledged(id: &str) -> bool {
    id.split('-').nth(2).is_some_and(|part| part.len() == 4 && !part.starts_with('7'))
}
#[derive(Default)]
struct Folded {
    ships: BTreeMap<String, Ship>,
    /// How many ships the account has.
    count: Option<u32>,
}
/// A claim: which ship it was for, the hull it lost and the one it got.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Claimed {
    pub at: i64,
    /// The ship's own id, which stays when its hull changes. It is private.
    #[serde(skip)]
    pub ship: String,
    pub class: Option<String>,
    /// None where the ship was not called up right after, nor saved.
    pub hull: Option<String>,
    /// The hull it had by the claim before, where that is known.
    pub before: Option<String>,
    /// Whether that hull is this ship's by an earlier claim. Else it is the
    /// last one seen of its kind, and the player can have two of a kind.
    pub sure: bool,
}
/// Which class each hull is, and whether that was worked out from a claim.
type Names = HashMap<String, (String, bool)>;
/// Who is who: the class of each hull, each claim, and the hulls of a ship
/// that is lent beside one of its own kind. `events` are in order.
fn hulls(events: &[Ev]) -> (Names, Vec<Claimed>, BTreeSet<String>) {
    let mut names = Names::new();
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (n, e) in events.iter().enumerate() {
        if let Ev::Helm { hull, class, .. } = e {
            names.insert(hull.clone(), (class.clone(), false));
        }
        if let Ev::Helm { hull, .. } | Ev::Called { hull, .. } | Ev::Save { hull, .. } = e {
            first.entry(hull).or_insert(n);
        }
    }
    let mut claims: Vec<Claimed> = vec![];
    for (n, e) in events.iter().enumerate() {
        let Ev::Claim { at, ship } = e else { continue };
        let next = events[n + 1..].iter().take_while(|x| !matches!(x, Ev::Claim { .. }));
        // One seen before is another ship, called up after the claim.
        let new = |hull: &str| first.get(hull) > Some(&n);
        let hull = next.clone().find_map(|x| match x {
            Ev::Called { at: then, hull } if then - at <= CLAIMED && new(hull) => Some(hull),
            _ => None,
        });
        // Still in storage, and a save soon after names a hull the log had not.
        let hull = hull.or_else(|| {
            next.clone().find_map(|x| match x {
                Ev::Save { at: then, hull, .. } if then - at <= NAMED && new(hull) && !names.contains_key(hull) => Some(hull),
                _ => None,
            })
        });
        let last = claims.iter().rev().filter(|c| c.ship == *ship);
        let class = hull.and_then(|h| names.get(h)).map(|c| c.0.clone());
        let class = class.or_else(|| last.clone().find_map(|c| c.class.clone()));
        // Else the last hull of the kind that the player had to do with.
        let before = last.clone().find_map(|c| c.hull.clone());
        let sure = before.is_some();
        let before = before.or_else(|| {
            events[..n].iter().rev().find_map(|x| match x {
                Ev::Helm { hull, .. } | Ev::Called { hull, .. } | Ev::Save { hull, .. } => {
                    (names.get(hull).map(|c| &c.0) == Some(class.as_ref()?)).then(|| hull.clone())
                }
                _ => None,
            })
        });
        if let (Some(hull), Some(class)) = (hull, &class) {
            names.entry(hull.clone()).or_insert_with(|| (class.clone(), true));
        }
        claims.push(Claimed { at: *at, ship: ship.clone(), class, hull: hull.cloned(), before, sure });
    }
    let bought: BTreeSet<&String> = claims.iter().filter(|c| !pledged(&c.ship)).filter_map(|c| c.class.as_ref()).collect();
    let lent = claims.iter().filter(|c| pledged(&c.ship) && c.class.as_ref().is_some_and(|x| bought.contains(x)));
    let lent = lent.filter_map(|c| c.hull.clone()).collect();
    (names, claims, lent)
}
fn fold(mut events: Vec<Ev>, fixes: &[Fix]) -> Folded {
    events.sort_by_key(Ev::at);
    let (names, _, lent) = hulls(&events);
    let mut out = Folded::default();
    let mut fixes = fixes.iter().peekable();
    let ship = |ships: &mut BTreeMap<String, Ship>, class: &str| {
        ships.entry(class.to_owned()).or_insert_with(|| Ship::new(class));
    };
    let mut apply = |ships: &mut BTreeMap<String, Ship>, until: i64| {
        while let Some(f) = fixes.next_if(|f| f.at <= until) {
            ship(ships, &f.class);
            if let Some(s) = ships.get_mut(&f.class) {
                s.fix(f);
            }
        }
    };
    for e in &events {
        apply(&mut out.ships, e.at());
        let hull = match e {
            Ev::Save { hull, .. } | Ev::Insured { hull, .. } | Ev::Called { hull, .. } | Ev::Helm { hull, .. } => hull,
            Ev::Count { n, .. } => {
                out.count = Some(*n);
                continue;
            }
            Ev::Bought { .. } | Ev::Claim { .. } => continue,
        };
        let Some((class, guessed)) = names.get(hull) else { continue };
        let key = if lent.contains(hull) { format!("{class}{LENT}") } else { class.clone() };
        let s = out.ships.entry(key).or_insert_with(|| Ship::new(class));
        s.board(hull);
        s.guessed |= guessed;
        match e {
            Ev::Save { at, out, put, .. } => s.save(class, *at, out, put),
            Ev::Insured { at, .. } => s.insure(*at),
            Ev::Called { at, .. } => s.called = *at,
            _ => {}
        }
    }
    apply(&mut out.ships, i64::MAX);
    out
}

#[derive(Default)]
struct Tail {
    tag: String,
    offset: u64,
    reader: Reader,
}
impl Tail {
    fn follow(&mut self, path: &Path) -> std::io::Result<()> {
        let mut file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        if len < 128 {
            return Ok(());
        }
        let tag = drivers::header(&mut file)?;
        if self.tag != tag || self.offset > len {
            *self = Self { tag, ..Default::default() };
        }
        while self.offset < len {
            file.seek(SeekFrom::Start(self.offset))?;
            let mut buf = vec![];
            (&mut file).take((len - self.offset).min(CHUNK)).read_to_end(&mut buf)?;
            let Some(last) = buf.iter().rposition(|c| *c == b'\n') else { break };
            for row in buf[..=last].split(|c| *c == b'\n').filter(|r| Reader::wants(r)) {
                self.reader.observe(String::from_utf8_lossy(row).trim_end());
            }
            self.offset += last as u64 + 1;
        }
        Ok(())
    }
}
/// What the player's own logs and corrections say. The logs of the game do
/// not stay forever, so what was read of them is kept.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    reading: u32,
    logs: BTreeMap<String, Vec<Ev>>,
    fixes: Vec<Fix>,
    /// Ships that were bought and are not to be offered for Hangar.
    declined: BTreeSet<String>,
}
#[derive(Default)]
struct Inner {
    /// Old logs still to read.
    left: usize,
    book: Book,
    live: Tail,
    /// A ship of the account that sits under the player, and since when.
    seat: Option<(String, i64)>,
}
pub struct Fitted {
    path: Option<String>,
    inner: Mutex<Inner>,
}
impl Fitted {
    pub fn open(mock: bool) -> Self {
        if mock {
            let logs = BTreeMap::from([("sample".into(), sample(earnings::now()))]);
            let book = Book { reading: READING, logs, ..Default::default() };
            return Self { path: None, inner: Mutex::new(Inner { book, ..Default::default() }) };
        }
        Self::at(".local/fitted-live.json")
    }
    pub(crate) fn at(path: &str) -> Self {
        let mut book: Book = crate::store::get(path);
        if book.reading < READING {
            // Read again what is still there. A log that is gone stays as it was.
            let there = game::old_logs();
            book.logs.retain(|name, _| !there.join(name).exists());
            book.reading = READING;
        }
        Self { path: Some(path.into()), inner: Mutex::new(Inner { book, ..Default::default() }) }
    }
    fn save(&self, book: &Book) -> std::io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        crate::store::put(path, serde_json::to_vec(book)?)
    }
    pub(crate) fn live(&self, log: &Path) {
        if let Err(e) = self.inner.lock().unwrap().live.follow(log)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error=%e, "Loadouts: the game log could not be read");
        }
    }
    pub(crate) fn backups(&self, dir: &Path) {
        let Ok(files) = fs::read_dir(dir) else { return };
        let known: BTreeSet<String> = self.inner.lock().unwrap().book.logs.keys().cloned().collect();
        let mut new: Vec<(SystemTime, String)> = files.flatten().filter_map(|f| {
            let name = f.file_name().into_string().ok()?;
            let changed: SystemTime = f.metadata().ok()?.modified().ok()?;
            // The game may still be copying a file this young.
            let done = changed.elapsed().is_ok_and(|age| age.as_secs() > 30);
            (name.starts_with("Game Build(") && name.ends_with(".log") && done && !known.contains(&name)).then_some((changed, name))
        }).collect();
        new.sort();
        new.reverse();
        let total = new.len();
        let batch = new.into_iter().take(BATCH);
        let read: Vec<_> = batch.filter_map(|(_, name)| Some((name.clone(), read(&dir.join(&name)).ok()?))).collect();
        let mut inner = self.inner.lock().unwrap();
        inner.left = total.saturating_sub(read.len());
        if read.is_empty() {
            return;
        }
        inner.book.logs.extend(read);
        if let Err(e) = self.save(&inner.book) {
            tracing::warn!(error=%e, "Loadouts not saved");
        }
    }
    /// Every claim the logs since `SINCE` tell of, the oldest first.
    pub fn claims(&self) -> Vec<Claimed> {
        hulls(&self.events()).1
    }
    fn events(&self) -> Vec<Ev> {
        let inner = self.inner.lock().unwrap();
        let mut events: Vec<Ev> = inner.book.logs.values().flatten().cloned().collect();
        events.extend(inner.live.reader.events.iter().cloned());
        // The end of a session is in the live log and, once it was rotated, in
        // an old one too.
        events.sort_by_key(Ev::at);
        events.dedup();
        events
    }
    fn folded(&self) -> Folded {
        let fixes = self.inner.lock().unwrap().book.fixes.clone();
        fold(self.events(), &fixes)
    }
    /// What a ship carries, by its class. One the log never named has what it
    /// is sold with.
    pub fn slots(&self, class: &str) -> Vec<Slot> {
        self.folded().ships.remove(class).map_or_else(|| factory(class), |s| s.slots)
    }
    /// The same for several ships at once, which reads the logs' record once.
    pub fn all<'a>(&self, classes: impl Iterator<Item = &'a str>) -> Vec<Vec<Slot>> {
        let ships = self.folded().ships;
        classes.map(|c| ships.get(c).map_or_else(|| factory(c), |s| s.slots.clone())).collect()
    }
    /// The reminder to insure a ship whose parts changed, or none: when it is
    /// called up, and when the player sits down in it.
    fn remind(&self, seat: Option<&str>, now: i64, name: &dyn Fn(&str) -> String) -> Option<Value> {
        let seated = {
            let mut inner = self.inner.lock().unwrap();
            if inner.seat.as_ref().map(|s| s.0.as_str()) != seat {
                inner.seat = seat.map(|s| (s.to_owned(), now));
            }
            inner.seat.clone()
        };
        let folded = self.folded();
        let due = folded.ships.iter().filter_map(|(class, s)| {
            let sat = seated.as_ref().filter(|x| x.0 == class.trim_end_matches(LENT)).map_or(0, |x| x.1);
            let (kind, at) = if sat > s.called { ("seat", sat) } else { ("called", s.called) };
            let fresh = s.saved > 0 && at > s.saved && (0..REMIND).contains(&(now - at));
            (fresh && !s.open().is_empty()).then_some((at, kind, class, s))
        });
        let (at, kind, class, s) = due.max_by_key(|d| d.0)?;
        Some(json!({
            "id": format!("insure-{}-{kind}-{at}", s.hull),
            "title": format!("{} is not insured as it is now", name(class.trim_end_matches(LENT))),
            "text": told(&s.open()),
            "note": "You saved a new loadout and did not insure it after. If the ship is lost, a claim brings back the old parts.",
        }))
    }
}
/// "2 Snowpack to 2 BriskAir IC-20, 8 Thunderbolt III Missile put in".
fn told(changes: &[(&str, &str)]) -> String {
    let title = |class: &str| {
        let known = item(class).map(|i| i.name.clone());
        known.or_else(|| crate::names::readable(class)).unwrap_or_else(|| "another part".into())
    };
    let mut sums: Vec<((String, String), u32)> = vec![];
    for (was, now) in changes {
        let of = |c: &str| if c.is_empty() { String::new() } else { title(c) };
        let pair = (of(was), of(now));
        match sums.iter_mut().find(|s| s.0 == pair) {
            Some(s) => s.1 += 1,
            None => sums.push((pair, 1)),
        }
    }
    let many = |n: u32, name: &str| if n == 1 { name.to_owned() } else { format!("{n} {name}") };
    let mut lines: Vec<String> = sums
        .iter()
        .map(|((was, now), n)| match (was.is_empty(), now.is_empty()) {
            (true, _) => format!("{} put in", many(*n, now)),
            (_, true) => format!("{} taken out", many(*n, was)),
            _ => format!("{} to {now}", many(*n, was)),
        })
        .collect();
    let more = lines.len().saturating_sub(3);
    lines.truncate(3);
    if more > 0 {
        lines.push(format!("{more} more"));
    }
    lines.join(", ")
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    /// The class of the ship.
    ship: String,
    sort: String,
    size: i64,
    from: String,
    to: String,
}
fn view(app: &App) -> Value {
    let folded = app.fitted.folded();
    let mut classes: Vec<String> = app.hangar.mine().into_iter().map(|s| s.3).filter(|c| !c.is_empty()).collect();
    classes.sort();
    let twice: BTreeSet<String> = classes.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0].clone()).collect();
    classes.dedup();
    classes.extend(folded.ships.keys().filter(|k| k.ends_with(LENT)).cloned());
    let ships: Vec<Value> = classes
        .iter()
        .map(|class| {
            let blank = Ship::new(class);
            let s = folded.ships.get(class).unwrap_or(&blank);
            let mut slots: Vec<&Slot> = s.slots.iter().collect();
            let rank = |s: &Slot| SORTS.iter().position(|x| *x == s.sort);
            slots.sort_by_key(|s| (rank(s), -s.size));
            json!({
                "class": class, "slots": slots, "twice": twice.contains(class),
                "saved": s.saved, "insured": s.insured, "guessed": s.guessed,
                "open": if s.open().is_empty() { Value::Null } else { told(&s.open()).into() },
            })
        })
        .collect();
    let mut bought: BTreeMap<String, Vec<(i64, i64)>> = BTreeMap::new();
    for e in app.fitted.events() {
        if let Ev::Bought { at, class, price } = e {
            bought.entry(class).or_default().push((at, price));
        }
    }
    let (declined, left) = {
        let inner = app.fitted.inner.lock().unwrap();
        (inner.book.declined.clone(), inner.left)
    };
    let have = |class: &str| app.hangar.entries().iter().filter(|e| e.2.eq_ignore_ascii_case(class)).count();
    let missing: Vec<Value> = bought
        .iter()
        .filter(|(class, list)| list.len() > have(class) && !declined.contains(*class))
        .map(|(class, list)| json!({"class": class, "name": vehicle(class), "n": list.len() - have(class), "bought": list}))
        .collect();
    json!({"ships": ships, "count": folded.count, "since": SINCE, "missing": missing, "left": left})
}
pub async fn get(State(app): State<Arc<App>>, Extension(access): Extension<Access>) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    tokio::task::spawn_blocking(move || Json(view(&app))).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
/// What a mount of the ship can hold, for a correction.
fn others(class: &str, sort: &str, size: i64) -> Vec<&'static str> {
    let Some((_, ship)) = shops::ship(class.trim_end_matches(LENT)) else { return vec![] };
    let mut names: Vec<_> = shops::items()
        .filter(|i| i.sort == sort && i.size == Some(size) && (shops::fits(ship, i) || sort == "Missile"))
        .map(|i| i.name.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mount {
    ship: String,
    sort: String,
    size: i64,
}
pub async fn choices(axum::extract::Query(m): axum::extract::Query<Mount>) -> Json<Value> {
    Json(json!(others(&m.ship, &m.sort, m.size)))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decline {
    class: String,
}
/// A ship that was bought is no longer the player's, or was never wanted here.
pub async fn decline(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(d): Json<Decline>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    // A class as the game writes one, and a list that cannot grow without end.
    if !crate::ship_models::valid(&d.class) || vehicle(&d.class).is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    {
        let mut inner = app.fitted.inner.lock().unwrap();
        if inner.book.declined.len() >= MOST && !inner.book.declined.contains(&d.class) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let mut book = inner.book.clone();
        book.declined.insert(d.class);
        app.fitted.save(&book).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        inner.book = book;
    }
    Ok(Json(view(&app)))
}
pub async fn change(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(e): Json<Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let slots = app.fitted.slots(&e.ship);
    if !slots.iter().any(|s| s.sort == e.sort && s.size == e.size && s.name == e.from) {
        return Err(StatusCode::NOT_FOUND);
    }
    if e.to != e.from && !others(&e.ship, &e.sort, e.size).contains(&e.to.as_str()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    {
        let mut inner = app.fitted.inner.lock().unwrap();
        if inner.book.fixes.len() >= MOST {
            return Err(StatusCode::BAD_REQUEST);
        }
        let mut book = inner.book.clone();
        book.fixes.push(Fix { at: earnings::now(), class: e.ship, sort: e.sort, size: e.size, from: e.from, to: e.to });
        app.fitted.save(&book).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        inner.book = book;
    }
    Ok(Json(view(&app)))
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
                state.fitted.live(log);
                if turn.is_multiple_of(20) || state.fitted.inner.lock().unwrap().left > 0 {
                    state.fitted.backups(&log.with_file_name("logbackups"));
                }
                let frame = state.feed.display.borrow()["data"]["vehicleClass"].as_str().map(str::to_owned);
                let name = |class: &str| crate::incidents::ship(&state, class);
                let card = state.fitted.remind(frame.as_deref(), earnings::now(), &name);
                state.feed.incidents.uninsured(card);
            })
            .await;
        }
    });
}
/// A swap and what followed, for the simulator.
fn sample(now: i64) -> Vec<Ev> {
    let hull = || "1000000000001".to_owned();
    let port = |n: u8, class: &str| (format!("1000000000001/hardpoint_{n}"), class.to_owned());
    vec![
        Ev::Helm { at: now - 90 * 60_000, hull: hull(), class: "RSI_Aurora_Mk2".into() },
        Ev::Save {
            at: now - 80 * 60_000,
            hull: hull(),
            out: vec![],
            put: vec![port(1, "KLWE_LaserRepeater_S3"), port(2, "KLWE_LaserRepeater_S3")],
        },
        Ev::Insured { at: now - 79 * 60_000, hull: hull() },
        Ev::Count { at: now - 78 * 60_000, n: 3 },
        Ev::Bought { at: now - 70 * 60_000, class: "KRIG_P52_Merlin".into(), price: 283_500 },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    const LOG: &str = include_str!("../examples/fitted/Game.log.txt");
    fn events() -> Vec<Ev> {
        let mut reader = Reader::default();
        for row in LOG.lines().filter(|r| Reader::wants(r.as_bytes())) {
            reader.observe(row);
        }
        reader.events
    }
    fn has(s: &Ship, sort: &str) -> Vec<(String, u32, How)> {
        let mut list: Vec<_> = s.slots.iter().filter(|x| x.sort == sort).map(|x| (x.name.clone(), x.n, x.how)).collect();
        list.sort_by(|a, b| a.0.cmp(&b.0));
        list
    }
    fn part(name: &str, n: u32, how: How) -> (String, u32, How) {
        (name.into(), n, how)
    }
    #[test]
    fn swaps_and_insurance_are_read() {
        let events = events();
        let swaps: Vec<_> =
            events.iter().filter_map(|e| if let Ev::Save { out, put, .. } = e { Some((out.len(), put.len())) } else { None }).collect();
        assert_eq!(swaps, [(0, 8), (2, 2), (2, 2), (2, 2)]);
        assert_eq!(events.iter().filter(|e| matches!(e, Ev::Insured { .. })).count(), 1);
        assert_eq!(events.iter().filter(|e| matches!(e, Ev::Count { n: 4, .. })).count(), 1);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn the_log_changes_what_the_factory_put_in() {
        let all = fold(events(), &[]);
        let s = &all.ships["DRAK_Corsair"];
        // The coolers were not the factory's when they first came out.
        assert_eq!(has(s, "Cooler"), [part("BriskAir IC-20", 2, How::Log)]);
        assert_eq!(has(s, "Missile"), [part("Thunderbolt III Missile", 8, How::Log)]);
        assert_eq!(has(s, "Radar"), [part("Chernykh", 1, How::Factory)]);
        assert_eq!(all.count, Some(4));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn only_a_real_change_wants_insurance() {
        let all = events();
        let saves: Vec<usize> = (0..all.len()).filter(|n| matches!(all[*n], Ev::Save { .. })).collect();
        // The log names the ship only later, once it was flown.
        let helm = all.iter().find(|e| matches!(e, Ev::Helm { .. })).unwrap();
        let open = |n: usize| {
            let seen: Vec<Ev> = all[..=n].iter().chain([helm]).cloned().collect();
            told(&fold(seen, &[]).ships["DRAK_Corsair"].open())
        };
        assert_eq!(open(saves[0]), "8 Thunderbolt III Missile put in");
        assert_eq!(open(saves[1]), "2 Snowpack to BriskAir IC-20, 8 Thunderbolt III Missile put in");
        assert_eq!(open(saves[2]), "8 Thunderbolt III Missile put in");
        // The third was saved and insured.
        assert_eq!(open(all.len() - 1), "");
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_claim_brings_back_what_was_insured() {
        let mut all = events();
        let at = all.last().unwrap().at();
        let snow = |at, hull: &str| Ev::Save {
            at,
            hull: hull.into(),
            out: vec![(format!("{hull}/hardpoint_cooler_a"), "COOL_IASI_S02_Name".into())],
            put: vec![(format!("{hull}/hardpoint_cooler_a"), "COOL_JUST_S02_Snowpack_SCItem".into())],
        };
        all.push(snow(at + 1000, "1000000007001"));
        assert_eq!(has(&fold(all.clone(), &[]).ships["DRAK_Corsair"], "Cooler").len(), 2);
        all.push(Ev::Claim { at: at + 2000, ship: "a".into() });
        all.push(Ev::Called { at: at + 9000, hull: "2".into() });
        all.push(Ev::Helm { at: at + 20_000, hull: "2".into(), class: "DRAK_Corsair".into() });
        let s = &fold(all.clone(), &[]).ships["DRAK_Corsair"];
        assert_eq!(has(s, "Cooler"), [part("BriskAir IC-20", 2, How::Log)]);
        assert!(s.open().is_empty() && !s.guessed);
        let claims = hulls(&all).1;
        assert_eq!((claims[0].class.as_deref(), claims[0].hull.as_deref()), (Some("DRAK_Corsair"), Some("2")));
        // The next claim is not called up, and the hull saved next is that ship.
        all.push(Ev::Claim { at: at + 30_000, ship: "a".into() });
        all.push(snow(at + 90_000, "3"));
        let s = &fold(all, &[]).ships["DRAK_Corsair"];
        assert_eq!((s.hull.as_str(), s.guessed), ("3", true));
        assert_eq!(s.open().len(), 1);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn the_player_has_the_last_word_until_the_next_swap() {
        let all = events();
        let fix = |at, from: &str, to: &str| Fix {
            at,
            class: "DRAK_Corsair".into(),
            sort: "Cooler".into(),
            size: 2,
            from: from.into(),
            to: to.into(),
        };
        let end = all.last().unwrap().at();
        let coolers = |fixes: &[Fix]| has(&fold(all.clone(), fixes).ships["DRAK_Corsair"], "Cooler");
        assert_eq!(coolers(&[fix(end + 1, "BriskAir IC-20", "Boreal")]), [part("Boreal", 2, How::You)]);
        assert_eq!(coolers(&[fix(1, "Frost-Star EX", "Snowpack")]), [part("BriskAir IC-20", 2, How::Log)]);
        assert!(others("DRAK_Corsair", "Cooler", 2).contains(&"Boreal"));
    }
    #[test]
    fn the_reminder_comes_when_the_ship_does() {
        let mut all = events();
        let at = all.last().unwrap().at();
        let port = || "1000000007001/hardpoint_radar".to_owned();
        all.push(Ev::Save {
            at: at + 1000,
            hull: "1000000007001".into(),
            out: vec![(port(), "RADR_WLOP_S02_Capitan".into())],
            put: vec![(port(), "RADR_IASI_S02_Name".into())],
        });
        let me = |events: Vec<Ev>| Fitted {
            path: None,
            inner: Mutex::new(Inner {
                book: Book { reading: READING, logs: BTreeMap::from([("a".into(), events)]), ..Default::default() },
                ..Default::default()
            }),
        };
        let name = |_: &str| "Drake Corsair".to_owned();
        assert_eq!(me(all.clone()).remind(None, at + 2000, &name), None);
        let sat = me(all.clone());
        let card = sat.remind(Some("DRAK_Corsair"), at + 5000, &name).unwrap();
        assert_eq!(card["title"], "Drake Corsair is not insured as it is now");
        // The same card while it shows, and none after.
        assert_eq!(sat.remind(Some("DRAK_Corsair"), at + 9000, &name).unwrap()["id"], card["id"]);
        assert_eq!(sat.remind(Some("DRAK_Corsair"), at + 5000 + REMIND, &name), None);
        assert_eq!(sat.remind(Some("AEGS_Gladius"), at + 5000, &name), None);
        all.push(Ev::Called { at: at + 60_000, hull: "1000000007001".into() });
        assert!(me(all.clone()).remind(None, at + 61_000, &name).is_some());
        all.push(Ev::Insured { at: at + 62_000, hull: "1000000007001".into() });
        assert_eq!(me(all).remind(None, at + 63_000, &name), None);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_ship_lent_for_a_month_stands_apart() {
        let swap = |at, hull: &str, to: &str| Ev::Save { at, hull: hull.into(), out: vec![], put: vec![(format!("{hull}/hardpoint_radar"), to.into())] };
        let class = "ANVL_Hornet_F7C_Mk2";
        let mut all = vec![];
        for (at, id, hull, radar) in [
            (0, "01a00c2c-8f80-7b0e-8000-000000000001", "11", "RADR_IASI_S01_Name"),
            (100_000, "144b73ab-72b7-4b0e-8000-000000000002", "22", "RADR_GRNP_S01_Tige"),
        ] {
            all.push(Ev::Claim { at, ship: id.into() });
            all.push(Ev::Called { at: at + 9000, hull: hull.into() });
            all.push(Ev::Helm { at: at + 20_000, hull: hull.into(), class: class.into() });
            all.push(swap(at + 30_000, hull, radar));
        }
        // Another ship called up right after a claim is not the claimed one.
        all.push(Ev::Claim { at: 200_000, ship: "144b73ab-72b7-4b0e-8000-000000000003".into() });
        all.push(Ev::Called { at: 209_000, hull: "11".into() });
        let ships = fold(all, &[]).ships;
        assert_eq!(has(&ships[class], "Radar"), [part("Delphi RS-10", 1, How::Log)]);
        assert_eq!(has(&ships[&format!("{class}{LENT}")], "Radar"), [part("Tige", 1, How::Log)]);
    }
    /// What this PC's own logs say: `FITTED_LOGS=<LIVE folder>`.
    #[test]
    #[ignore = "Reads this PC's own game logs"]
    fn local_logs() {
        let live = std::env::var("FITTED_LOGS").expect("the LIVE folder");
        let me = Fitted { path: None, inner: Mutex::default() };
        let started = std::time::Instant::now();
        me.backups(&Path::new(&live).join("logbackups"));
        while me.inner.lock().unwrap().left > 0 {
            me.backups(&Path::new(&live).join("logbackups"));
        }
        for e in me.events().iter().filter(|e| matches!(e, Ev::Bought { .. })) {
            println!("{e:?}");
        }
        me.live(&Path::new(&live).join("Game.log"));
        println!("read in {:?}, folded in {:?}", started.elapsed(), {
            let t = std::time::Instant::now();
            me.folded();
            t.elapsed()
        });
        let all = me.folded();
        println!("{:?} ships on the account", all.count);
        for c in me.claims() {
            println!("claim {c:?}");
        }
        for (class, s) in &all.ships {
            let changed: Vec<_> = s.slots.iter().filter(|x| x.how != How::Factory).map(|x| format!("{} {}", x.n, x.name)).collect();
            println!("{class}: {} | open: {} | saved {} insured {} guessed {}", changed.join(", "), told(&s.open()), s.saved, s.insured, s.guessed);
        }
    }
}
