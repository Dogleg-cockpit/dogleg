//! The star map of the player's own travels. Where places are comes from the
//! game files (`atlas.json`). Where the player has been comes from the game's
//! logs: where each plotted route starts, what it leads to, and where the
//! inventory was opened. The game reports no position. A jump is drawn only
//! between two places the log names. Two things are worked out here: where a
//! jump was cut short, on its line at the distance the game said was left, and
//! where a jump leads that the game does not name, by how far away it is.
use crate::{App, career, drivers, game, earnings, incidents, runs};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::{Arc, LazyLock},
    time::{Duration, SystemTime},
};

/// Raised when the old logs hold something new to read.
const READING: u32 = 2;
/// The same death is said more than once within seconds.
const AGAIN: i64 = 10_000;
/// Old logs read in one go, so the newest are counted soon.
const BATCH: usize = 12;
const CHUNK: u64 = 4 * 1024 * 1024;
/// The lines this page reads, by what follows the time.
const MINE: [&[u8]; 6] = [
    b" [Notice] <QT Replica Abort In Flight>",
    b" [Notice] <Quantum Drive Arrived",
    b" [Notice] <Calculate Route>",
    b" [Notice] <RequestLocationInventory>",
    b" [Notice] <[ActorState] Dead>",
    b" [Notice] <Join PU>",
];
/// The game's quantum travel state while under way.
const TRAVELING: i64 = 4;
const ALIGNING: i64 = 3;
/// A jump the game reported and an arrival in the log are the same one when
/// they end this close together.
const SAME: i64 = 45_000;
/// The game measures along its own path, which may be a little longer than the
/// line between two places. Farther to go than this many times the line means
/// that the jump set out from somewhere else.
const SLACK: f64 = 1.02;
/// A jump that ends with no more than this many kilometers left has arrived.
const THERE: f64 = 50_000.;
/// How well a distance the game tells fits the map, in kilometers. Measured
/// jumps between known places came within 3,000, and one from a point where
/// the jump before was cut short within 21,000.
const FIT: f64 = 30_000.;
/// Places nearer to one another than this are one stop on a jump's scale.
const CLOSE: f64 = 500_000.;
/// The place the game names must stay the same this long to count.
const SETTLED: i64 = 5000;
/// The log calls a jump cut short arrived as well, in the same second.
const ECHO: i64 = 5000;
/// Places kept from the game's own reports.
const SPOTS: usize = 1000;
/// Jumps kept from the game's own reports.
const TRIPS: usize = 4000;

#[derive(Deserialize)]
struct Place {
    id: String,
    name: String,
    system: String,
    kind: String,
    pos: [f64; 3],
    #[serde(default)]
    at: String,
    #[serde(default)]
    entity: String,
    #[serde(default)]
    hide: bool,
}
struct Map {
    version: String,
    rings: Value,
    places: Vec<Place>,
    systems: Vec<String>,
    by_id: HashMap<String, usize>,
    by_entity: HashMap<String, usize>,
    by_name: HashMap<String, Vec<usize>>,
    /// Names the game gives to many spots at once, with the systems they are in.
    many: HashMap<String, Vec<usize>>,
}
static MAP: LazyLock<Map> = LazyLock::new(|| {
    let table: Value = serde_json::from_str(crate::tables::ATLAS).expect("valid atlas");
    let places: Vec<Place> = serde_json::from_value(table["places"].clone()).expect("valid places");
    let mut map = Map {
        version: table["version"].as_str().unwrap_or_default().into(),
        rings: table["rings"].clone(),
        systems: vec![],
        by_id: HashMap::new(),
        by_entity: HashMap::new(),
        by_name: HashMap::new(),
        many: HashMap::new(),
        places,
    };
    for (i, p) in map.places.iter().enumerate() {
        if !map.systems.contains(&p.system) {
            map.systems.push(p.system.clone());
        }
        map.by_id.insert(p.id.clone(), i);
        if !p.entity.is_empty() {
            map.by_entity.insert(p.entity.to_lowercase(), i);
        }
        map.by_name.entry(p.name.clone()).or_default().push(i);
    }
    for m in table["many"].as_array().into_iter().flatten() {
        if let Some(system) = m["system"].as_str().and_then(|s| map.system(s)) {
            map.many.entry(m["name"].as_str().unwrap_or_default().into()).or_default().push(system);
        }
    }
    map
});
impl Map {
    fn system(&self, name: &str) -> Option<usize> {
        self.systems.iter().position(|s| s == name)
    }
    fn of(&self, place: usize) -> usize {
        self.system(&self.places[place].system).unwrap_or(0)
    }
    /// The place the log means by "requested inventory for Location[...]".
    fn code(&self, code: &str) -> Option<usize> {
        let id = code.split(" (").next().unwrap_or(code).trim().to_lowercase();
        // The one station whose code is no star map record.
        if id == "grimhex" {
            return self.by_name.get("Grim HEX").and_then(|c| c.first().copied());
        }
        self.by_id.get(&id).copied()
    }
    /// What a route leads to, when the log names a place.
    fn target(&self, to: &str) -> Option<usize> {
        let key = to.trim().to_lowercase();
        let place = self.by_entity.get(&key).or_else(|| self.by_id.get(&key)).copied()?;
        (self.places[place].kind != "star").then_some(place)
    }
    fn span(&self, a: usize, b: usize) -> Option<f64> {
        let (a, b) = (&self.places[a], &self.places[b]);
        (a.system == b.system).then(|| apart(a.pos, b.pos))
    }
}
impl Map {
    /// Where a jump leads that the game gives no name for: the one stop at
    /// just the distance it told as the jump began.
    fn at_distance(&self, system: usize, start: [f64; 3], whole: f64) -> Option<usize> {
        let mut fits: Vec<(f64, usize)> = (0..self.places.len())
            .filter(|i| {
                let p = &self.places[*i];
                // What stands on a planet has no true position here.
                let ground = matches!(p.kind.as_str(), "city" | "outpost" | "site")
                    && self.by_id.get(&p.at).is_some_and(|up| matches!(self.places[*up].kind.as_str(), "planet" | "moon"));
                !p.hide && !ground && !matches!(p.kind.as_str(), "star" | "rocks") && self.of(*i) == system
            })
            .map(|i| ((apart(start, self.places[i].pos) - whole).abs(), i))
            .filter(|(off, _)| *off <= FIT)
            .collect();
        fits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let best = fits.first()?.1;
        fits.iter().all(|(_, i)| apart(self.places[*i].pos, self.places[best].pos) < CLOSE).then_some(best)
    }
}
fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}
/// The point on the line from `a` to `b` with `left` still to go.
fn short_of(a: [f64; 3], b: [f64; 3], left: f64) -> Option<[f64; 3]> {
    let whole = apart(a, b);
    (whole > 0. && left >= 0. && left <= whole * SLACK).then(|| {
        let left = (left / whole).min(1.);
        std::array::from_fn(|i| b[i] + (a[i] - b[i]) * left)
    })
}
/// What the game calls where a route starts.
#[derive(Debug, PartialEq)]
enum Spot {
    Place(usize),
    /// Open space in a system.
    Space(usize),
    Unknown,
}
/// `system` is where the player was last known to be, and `via` the system a
/// gateway station there leads to. Three stations are called "Pyro Gateway".
fn named(name: &str, system: Option<usize>, via: Option<usize>) -> Spot {
    let map = &*MAP;
    if let Some(s) = map.system(name.strip_suffix(" System").unwrap_or(name)) {
        return Spot::Space(s);
    }
    let Some(found) = map.by_name.get(name) else {
        // Ninety rock fields share one name. The system is still news.
        return match map.many.get(name).map(Vec::as_slice) {
            Some([one]) => Spot::Space(*one),
            Some(several) if system.is_some_and(|s| several.contains(&s)) => Spot::Space(system.unwrap()),
            _ => Spot::Unknown,
        };
    };
    let within = |s: Option<usize>| -> Vec<usize> {
        found.iter().copied().filter(|p| s.is_some_and(|s| map.of(*p) == s)).collect()
    };
    let (here, there) = (within(system), within(via));
    let pick = if !here.is_empty() {
        here
    } else if !there.is_empty() {
        there
    } else {
        found.clone()
    };
    match pick[..] {
        [one] => Spot::Place(one),
        [first, ..] if pick.iter().all(|p| map.of(*p) == map.of(first)) => Spot::Space(map.of(first)),
        _ => Spot::Unknown,
    }
}

/// What one line of a log says. No other player's name is read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "lowercase")]
enum Ev {
    /// Joined a server.
    Start { at: i64 },
    /// A route was plotted from one place to a thing, as the game names both.
    Route { at: i64, from: String, to: String, ship: String },
    /// A quantum jump ended.
    Arrive { at: i64 },
    /// A quantum jump was cut short, by the player or by a jammer.
    Cut { at: i64 },
    /// The inventory was opened at a place.
    Seen { at: i64, code: String },
    Dead { at: i64 },
}
impl Ev {
    fn at(&self) -> i64 {
        match self {
            Ev::Start { at } | Ev::Route { at, .. } | Ev::Arrive { at } | Ev::Cut { at } | Ev::Seen { at, .. } | Ev::Dead { at } => *at,
        }
    }
}
fn plain(text: &str) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 96 && !text.chars().any(char::is_control)).then_some(text)
}
#[derive(Default)]
struct Reader {
    events: Vec<Ev>,
    /// The last route and place said, which the game repeats many times.
    route: (String, String),
    code: String,
    dead: i64,
}
impl Reader {
    fn wants(&self, row: &[u8]) -> bool {
        row.get(26..).is_some_and(|r| MINE.iter().any(|kind| r.starts_with(kind)))
    }
    fn observe(&mut self, row: &str) {
        let (Some(at), Some(rest)) = (runs::stamp(row), row.get(26..)) else {
            return;
        };
        if rest.starts_with(" [Notice] <Quantum Drive Arrived") {
            self.events.push(Ev::Arrive { at });
            self.route = Default::default();
            self.code.clear();
        } else if rest.starts_with(" [Notice] <QT Replica Abort In Flight>") {
            // The game also says this as a jump ends where it should.
            if !rest.contains("LastExitReason: End of Journey ") {
                self.events.push(Ev::Cut { at });
                self.code.clear();
            }
        } else if rest.starts_with(" [Notice] <Calculate Route>") {
            let ends = row
                .split_once("Projected Start Location is ")
                .and_then(|(_, rest)| rest.split_once(" for route to destination "))
                .and_then(|(from, to)| Some((plain(from)?, plain(to.split(" [").next()?)?)));
            if let Some((from, to)) = ends
                && (self.route.0 != from || self.route.1 != to)
            {
                self.route = (from.into(), to.into());
                let ship = career::aboard(row).unwrap_or_default();
                self.events.push(Ev::Route { at, from: from.into(), to: to.into(), ship });
            }
        } else if rest.starts_with(" [Notice] <RequestLocationInventory>") {
            let code = row.split_once("for Location[").and_then(|(_, rest)| plain(rest.split_once(']')?.0));
            if let Some(code) = code
                && code != self.code
            {
                self.code = code.into();
                self.events.push(Ev::Seen { at, code: code.into() });
            }
        } else if rest.starts_with(" [Notice] <[ActorState] Dead>") {
            if at - self.dead > AGAIN {
                self.events.push(Ev::Dead { at });
                self.code.clear();
            }
            self.dead = at;
        } else if rest.starts_with(" [Notice] <Join PU>") {
            self.events.push(Ev::Start { at });
            self.route = Default::default();
            self.code.clear();
        }
    }
}
fn read(path: &Path) -> std::io::Result<Vec<Ev>> {
    let mut file = BufReader::with_capacity(1 << 20, fs::File::open(path)?);
    let (mut row, mut reader) = (vec![], Reader::default());
    loop {
        row.clear();
        if file.read_until(b'\n', &mut row)? == 0 {
            break;
        }
        if reader.wants(&row) {
            reader.observe(String::from_utf8_lossy(&row).trim_end());
        }
    }
    Ok(reader.events)
}

/// A jump as the game itself reported it while under way: where to, and when
/// it ended. The log of newer game builds names a route's end only by number.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trip {
    at: i64,
    /// Empty when the game did not say, as for most far stops and all beacons.
    to: String,
    /// Kilometers left when last told, which is where a jump cut short ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    left: Option<f64>,
    /// Kilometers to go as the jump began, when its beginning was seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    whole: Option<f64>,
}
/// Where the game itself said the player was, outside of a jump.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Near {
    at: i64,
    /// From the system down to the place, as in "Nyx System / Levski".
    name: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    trips: Vec<Trip>,
    #[serde(default)]
    spots: Vec<Near>,
}
#[derive(Default)]
struct Watch {
    book: Book,
    /// The jump under way, as last seen.
    open: Option<Trip>,
    /// The ship was seen outside of a jump, so the next one is seen whole.
    idle: bool,
    /// What the game names now, and since when.
    near: Option<Near>,
}
/// What a frame says about a jump's target.
#[derive(Debug, PartialEq)]
enum Target {
    /// Named by the game earlier in this jump, or nothing to look for.
    Known(Option<String>),
    /// Only told by its distance in kilometers.
    Far(f64),
}
/// Follows the game's own reports for the ends of jumps.
pub struct Trips {
    path: Option<String>,
    inner: Mutex<Watch>,
}
impl Trips {
    fn open(mock: bool) -> Self {
        let path: Option<String> = (!mock).then(|| ".local/trips-live.json".into());
        let book = path.as_ref().map(crate::store::get).unwrap_or_default();
        Self { path, inner: Mutex::new(Watch { book, ..Default::default() }) }
    }
    /// One frame from the game, as the displays get it.
    fn observe(&self, d: &Value, now: i64) {
        let inner = &mut *self.inner.lock().unwrap();
        let mut news = false;
        if d["jumpState"].as_i64() == Some(TRAVELING) {
            let to = d["dest"].as_str().and_then(plain).unwrap_or_default();
            let left = d["distance"].as_f64().filter(|m| *m >= 0.).map(|m| m / 1000.);
            inner.near = None;
            match &mut inner.open {
                // The name may come late or go early.
                Some(open) if to.is_empty() || open.to.is_empty() || open.to == to => {
                    open.at = now;
                    if !to.is_empty() {
                        open.to = to.into();
                    }
                    if inner.idle && open.whole.is_none() {
                        open.whole = left;
                    }
                    // The distance goes away early when the jump is cut short.
                    open.left = left.or(open.left);
                }
                _ => {
                    inner.open = Some(Trip { at: now, to: to.into(), left, whole: left.filter(|_| inner.idle) });
                }
            }
        } else if let Some(open) = &inner.open {
            // The state drops out for a frame now and then.
            if now - open.at > 3000 {
                inner.book.trips.extend(inner.open.take());
                let extra = inner.book.trips.len().saturating_sub(TRIPS);
                inner.book.trips.drain(..extra);
                (inner.idle, news) = (true, true);
            }
        } else {
            inner.idle = d["jumpState"].is_i64();
            let name = d["location"].as_str().and_then(plain).unwrap_or_default();
            if inner.near.as_ref().is_none_or(|n| n.name != name) {
                inner.near = Some(Near { at: now, name: name.into() });
            }
            // Said anew after every jump, since the same words can mean a
            // return to the place.
            let last = inner.book.spots.last();
            let jumped = inner.book.trips.last().map_or(0, |t| t.at);
            if let Some(near) = &inner.near
                && !name.is_empty()
                && now - near.at >= SETTLED
                && last.is_none_or(|l| l.name != name || l.at < jumped)
            {
                inner.book.spots.push(near.clone());
                let extra = inner.book.spots.len().saturating_sub(SPOTS);
                inner.book.spots.drain(..extra);
                news = true;
            }
        }
        if news
            && let Some(path) = &self.path
            && let Ok(text) = serde_json::to_vec(&inner.book)
            && let Err(e) = crate::store::put(path, text)
        {
            tracing::warn!(error=%e, "Star map: a jump was not saved");
        }
    }
    /// The target of a jump being lined up or under way that the game does
    /// not name in this frame.
    fn target(&self, d: &Value) -> Target {
        let km = d["distance"].as_f64().map(|m| m / 1000.);
        let named = d["dest"].as_str().is_some_and(|n| !n.is_empty());
        match d["jumpState"].as_i64() {
            _ if named => Target::Known(None),
            // Lined up and still standing, so this is all of the way.
            Some(ALIGNING) => km.map_or(Target::Known(None), Target::Far),
            Some(TRAVELING) => match &self.inner.lock().unwrap().open {
                Some(open) if !open.to.is_empty() => Target::Known(Some(open.to.clone())),
                Some(Trip { whole: Some(whole), .. }) => Target::Far(*whole),
                _ => Target::Known(None),
            },
            _ => Target::Known(None),
        }
    }
    /// All that is saved.
    fn told(&self) -> Book {
        self.inner.lock().unwrap().book.clone()
    }
    #[cfg(test)]
    fn all(&self) -> Vec<Trip> {
        self.inner.lock().unwrap().book.trips.clone()
    }
}

#[derive(Debug, Default, PartialEq)]
struct Leg {
    at: i64,
    from: Option<usize>,
    to: Option<usize>,
    ship: String,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Visit {
    n: u32,
    first: i64,
    last: i64,
    deaths: u32,
}
/// Where a jump was cut short: a point in open space, not a place.
#[derive(Clone, Debug, PartialEq)]
struct Out {
    at: i64,
    system: usize,
    pos: [f64; 3],
    /// Where the jump set out from. No place when that was such a point too.
    from: Option<usize>,
    start: [f64; 3],
    to: usize,
}
/// All logs put together, oldest first.
#[derive(Debug, Default)]
struct Story {
    legs: Vec<Leg>,
    visits: BTreeMap<usize, Visit>,
    /// Passages from one system to another: when, from, to.
    crossings: Vec<(i64, usize, usize)>,
    /// When each system was first seen.
    reached: BTreeMap<usize, i64>,
    /// Where the player was last known to be, and when.
    last: Option<(usize, i64)>,
    /// Where the last jump was cut short, until a place is seen again.
    out: Option<Out>,
    /// The point the next jump sets out from, when it is known.
    stood: Option<[f64; 3]>,
    /// The player has jumped on since, to where nothing says.
    astray: bool,
    system: Option<usize>,
    deaths: u32,
}
impl Story {
    fn enter(&mut self, system: usize, at: i64) {
        if let Some(old) = self.system
            && old != system
        {
            self.crossings.push((at, old, system));
        }
        self.system = Some(system);
        self.reached.entry(system).or_insert(at);
    }
    /// The player is at a place. This alone is no visit.
    fn stand(&mut self, place: usize, at: i64) {
        self.enter(MAP.of(place), at);
        self.last = Some((place, at));
        self.out = None;
        self.astray = false;
        // A route from "Nyx I" may begin at a station beside it, and the
        // station is the better point to measure from.
        let pos = MAP.places[place].pos;
        if self.stood.is_none_or(|p| apart(p, pos) > CLOSE) {
            self.stood = Some(pos);
        }
    }
    fn visit(&mut self, here: &mut Option<usize>, place: usize, at: i64) {
        self.stand(place, at);
        let v = self.visits.entry(place).or_default();
        if *here != Some(place) {
            v.n += 1;
        }
        if v.first == 0 {
            v.first = at;
        }
        v.last = at;
        *here = Some(place);
    }
    /// Where a jump leads from where the player stands, by its name or else by
    /// its distance.
    fn end(&self, trip: &Trip) -> Option<usize> {
        let system = self.system?;
        if !trip.to.is_empty() {
            return match named(&trip.to, Some(system), None) {
                Spot::Place(p) if MAP.of(p) == system => Some(p),
                _ => None,
            };
        }
        MAP.at_distance(system, self.stood?, trip.whole?)
    }
    /// The place where the player stands, unless that is a point in space.
    fn place(&self) -> Option<usize> {
        self.last.map(|l| l.0).filter(|_| self.stood.is_some() && self.out.is_none())
    }
}
/// What is put together, by when it was: the log's lines and the game's own
/// reports.
enum Step<'a> {
    Log(Ev),
    Trip(&'a Trip),
    Near(&'a Near),
}
fn fold(events: Vec<Ev>, book: &Book) -> Story {
    let map = &*MAP;
    let mut steps: Vec<(i64, Step)> = events.into_iter().map(|e| (e.at(), Step::Log(e))).collect();
    // The game's report of a jump comes before the log's line for its end.
    steps.extend(book.trips.iter().map(|t| (t.at - ECHO, Step::Trip(t))));
    steps.extend(book.spots.iter().map(|n| (n.at, Step::Near(n))));
    steps.sort_by_key(|s| s.0);
    let mut s = Story::default();
    // Where the player is now, a plotted route, and the last jump whose end
    // the log did not name: the next place seen is where it led.
    let mut here: Option<usize> = None;
    let mut plan: Option<(Option<usize>, String, String)> = None;
    let mut open: Option<usize> = None;
    // The end of the last jump the game reported, and when one was cut short.
    let mut ended: (i64, Option<usize>) = (0, None);
    let mut stopped = -ECHO * 2;
    for (_, step) in steps {
        match step {
            Step::Trip(t) => {
                let to = s.end(t);
                let Some(left) = t.left else {
                    // An older version did not keep how the jump ended.
                    ended = (t.at, to);
                    continue;
                };
                here = None;
                if left <= THERE {
                    ended = (t.at, to);
                    if let Some(p) = to {
                        s.stood = None;
                        s.stand(p, t.at);
                        continue;
                    }
                } else if let Some((to, begun)) = to.zip(s.stood)
                    && let Some(pos) = short_of(begun, map.places[to].pos, left)
                {
                    s.out = Some(Out { at: t.at, system: map.of(to), pos, from: s.place(), start: begun, to });
                    (s.stood, s.astray) = (Some(pos), false);
                    continue;
                }
                (s.stood, s.astray) = (None, true);
            }
            Step::Near(n) => {
                let Some(system) = n.name.split(" / ").next().and_then(|n| map.system(n.strip_suffix(" System").unwrap_or(n))) else {
                    continue;
                };
                let old = s.system.filter(|old| *old != system);
                s.enter(system, n.at);
                let spot = n.name.rsplit(" / ").next().map_or(Spot::Unknown, |n| named(n, Some(system), None));
                if let Spot::Place(p) = spot
                    && map.of(p) == system
                    && map.places[p].kind != "star"
                {
                    s.stand(p, n.at);
                } else if let Some(old) = old {
                    // Out of a jump point, beside the gateway back.
                    here = None;
                    s.stood = None;
                    let back = format!("{} Gateway", map.systems[old]);
                    match named(&back, Some(system), None) {
                        Spot::Place(p) if map.of(p) == system => s.stand(p, n.at),
                        _ => (s.out, s.astray) = (None, true),
                    }
                }
            }
            Step::Log(Ev::Start { .. }) => {
                (here, plan, open) = (None, None, None);
            }
            Step::Log(Ev::Route { at, from, to, ship }) => {
                // A gateway leads to the system in its name.
                let via = here.or(s.place()).and_then(|p| map.system(map.places[p].name.strip_suffix(" Gateway")?));
                let from = match named(&from, s.system, via) {
                    Spot::Place(p) => {
                        if let Some(leg) = open.take() {
                            s.legs[leg].to = Some(p);
                        }
                        s.visit(&mut here, p, at);
                        Some(p)
                    }
                    Spot::Space(system) => {
                        if s.system.is_some_and(|old| old != system) {
                            (s.stood, s.out, s.astray) = (None, None, true);
                        }
                        s.enter(system, at);
                        (here, open) = (None, None);
                        None
                    }
                    Spot::Unknown => {
                        (here, open) = (None, None);
                        None
                    }
                };
                plan = Some((from, to, ship));
            }
            // The plan stays: the same route may be taken up again.
            Step::Log(Ev::Cut { at }) => {
                (here, open) = (None, None);
                stopped = at;
            }
            Step::Log(Ev::Arrive { at }) => {
                if at - stopped <= ECHO {
                    continue;
                }
                let reported = (ended.0 - at).abs() <= SAME;
                let Some((from, to, ship)) = plan.take() else {
                    continue;
                };
                let to = map.target(&to).or(ended.1.filter(|_| reported));
                s.legs.push(Leg { at, from, to, ship });
                match to {
                    Some(p) => {
                        s.visit(&mut here, p, at);
                        open = None;
                    }
                    None => {
                        here = None;
                        (s.stood, s.astray) = (None, true);
                        open = Some(s.legs.len() - 1);
                    }
                }
            }
            Step::Log(Ev::Seen { at, code }) => {
                if let Some(p) = map.code(&code) {
                    if let Some(leg) = open.take() {
                        s.legs[leg].to = Some(p);
                    }
                    s.visit(&mut here, p, at);
                }
            }
            Step::Log(Ev::Dead { .. }) => {
                s.deaths += 1;
                if let Some(p) = here {
                    s.visits.entry(p).or_default().deaths += 1;
                }
                (here, open) = (None, None);
                (s.stood, s.out) = (None, None);
            }
        }
    }
    s
}

/// The live log, followed as it grows.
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
            let Some(last) = buf.iter().rposition(|c| *c == b'\n') else {
                break;
            };
            for row in buf[..=last].split(|c| *c == b'\n') {
                if self.reader.wants(row) {
                    self.reader.observe(String::from_utf8_lossy(row).trim_end());
                }
            }
            self.offset += last as u64 + 1;
        }
        Ok(())
    }
}
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    reading: u32,
    /// The lines of each finished log, by its file name.
    logs: BTreeMap<String, Vec<Ev>>,
}
#[derive(Default)]
struct Inner {
    saved: Saved,
    live: Tail,
    /// Old logs still to read.
    left: usize,
}
pub struct Atlas {
    /// Without one, as in the simulator, nothing is kept.
    path: Option<String>,
    inner: Mutex<Inner>,
    trips: Trips,
}
impl Atlas {
    pub fn open(mock: bool) -> Self {
        let trips = Trips::open(mock);
        if mock {
            let saved = Saved { reading: READING, logs: BTreeMap::from([("sample".into(), sample(earnings::now()))]) };
            return Self { path: None, inner: Mutex::new(Inner { saved, ..Default::default() }), trips };
        }
        // The file only saves reading old logs again, so a damaged one is dropped.
        let path = ".local/atlas-live.json";
        let saved = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .filter(|s| s.reading == READING)
            .unwrap_or_default();
        Self { path: Some(path.into()), inner: Mutex::new(Inner { saved, ..Default::default() }), trips }
    }
    fn live(&self, log: &Path) {
        let mut inner = self.inner.lock().unwrap();
        if let Err(e) = inner.live.follow(log)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error=%e, "Star map: the game log could not be read");
        }
    }
    /// Read some of the finished logs that are new here, the newest first.
    fn backups(&self, dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        let known: BTreeSet<String> = self.inner.lock().unwrap().saved.logs.keys().cloned().collect();
        let mut new: Vec<(SystemTime, String)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let fresh = name.starts_with("Game Build(") && name.ends_with(".log") && !known.contains(&name);
                fresh.then_some((e.metadata().ok()?.modified().ok()?, name))
            })
            .collect();
        new.sort();
        new.reverse();
        let total = new.len();
        let mut read_now = vec![];
        for (_, name) in new.into_iter().take(BATCH) {
            match read(&dir.join(&name)) {
                Ok(events) => read_now.push((name, events)),
                Err(e) => tracing::warn!(error=%e, "Star map: an old log could not be read"),
            }
        }
        let mut inner = self.inner.lock().unwrap();
        inner.left = total.saturating_sub(read_now.len());
        if read_now.is_empty() {
            return;
        }
        inner.saved.reading = READING;
        inner.saved.logs.extend(read_now);
        if let Some(path) = &self.path
            && let Ok(text) = serde_json::to_vec(&inner.saved)
            && let Err(e) = crate::store::put(path, text)
        {
            tracing::warn!(error=%e, "Star map not saved");
        }
    }
    /// All that is known, and how many old logs are still to read.
    fn story(&self) -> (Story, usize) {
        let (events, left) = {
            let inner = self.inner.lock().unwrap();
            let mut events: Vec<Ev> = inner.saved.logs.values().flatten().cloned().collect();
            events.extend(inner.live.reader.events.iter().cloned());
            (events, inner.left)
        };
        (fold(events, &self.trips.told()), left)
    }
    /// The stop a jump of `whole` kilometers leads to from where the player is.
    fn aim(&self, whole: f64) -> Option<String> {
        let to = self.story().0.end(&Trip { whole: Some(whole), ..Default::default() })?;
        Some(MAP.places[to].name.clone())
    }
    /// `name` turns a ship's class into its name.
    fn view(&self, name: &dyn Fn(&str) -> String) -> Value {
        let (story, left) = self.story();
        let map = &*MAP;
        // Places the star map shows, and hidden ones the player has been to.
        let shown: Vec<bool> = map.places.iter().enumerate().map(|(i, p)| {
            !p.hide || story.visits.contains_key(&i) || story.last.is_some_and(|l| l.0 == i) || story.out.as_ref().is_some_and(|o| o.to == i || o.from == Some(i))
        }).collect();
        let mut index = vec![usize::MAX; map.places.len()];
        let mut n = 0;
        for (i, on) in shown.iter().enumerate() {
            if *on {
                index[i] = n;
                n += 1;
            }
        }
        let places: Vec<Value> = map
            .places
            .iter()
            .enumerate()
            .filter(|(i, _)| shown[*i])
            .map(|(i, p)| {
                let v = story.visits.get(&i).copied().unwrap_or_default();
                // A place stands with what it sits on or circles: the
                // nearest of those that is shown.
                let mut up = map.by_id.get(&p.at);
                while let Some(at) = up
                    && !shown[*at]
                {
                    up = map.by_id.get(&map.places[*at].at);
                }
                let up = up.map(|up| index[*up]);
                json!({"n":p.name,"s":map.of(i),"k":p.kind,"p":p.pos,"a":up,"h":p.hide,
                    "v":v.n,"f":v.first,"l":v.last,"d":v.deaths})
            })
            .collect();
        let mut ships: Vec<&str> = vec![];
        let (mut km, mut drawn) = (0f64, 0u32);
        let legs: Vec<Value> = story
            .legs
            .iter()
            .map(|leg| {
                let ship = ships.iter().position(|s| *s == leg.ship).unwrap_or_else(|| {
                    ships.push(&leg.ship);
                    ships.len() - 1
                });
                if let Some(d) = leg.from.zip(leg.to).and_then(|(a, b)| map.span(a, b)) {
                    km += d;
                    drawn += 1;
                }
                let at = |p: Option<usize>| p.map_or(-1, |p| index[p] as i64);
                json!([leg.at, at(leg.from), at(leg.to), ship])
            })
            .collect();
        json!({
            "version":map.version,
            "systems":map.systems,
            "rings":map.rings,
            "places":places,
            "legs":legs,
            "ships":ships.iter().map(|class| if class.is_empty() { String::new() } else { name(class) }).collect::<Vec<_>>(),
            "crossings":story.crossings,
            "reached":story.reached.iter().map(|(s, at)| json!([s, at])).collect::<Vec<_>>(),
            "totals":{"jumps":story.legs.len(),"drawn":drawn,"km":km.round(),"deaths":story.deaths},
            "last":story.last.map(|(p, at)| json!({"place":index[p],"at":at})),
            // A point in open space: its system, where, the jump it was on, and
            // where that jump began.
            "out":story.out.map(|o| json!({"at":o.at,"s":o.system,"p":o.pos,"from":o.from.map(|p| index[p]),"start":o.start,"to":index[o.to]})),
            // The player has moved on from there to where nothing says.
            "astray":story.astray,
            "system":story.system,
            "left":left,
        })
    }
}
/// A made-up tour for the simulator, the same on every start: out from
/// Area18 through Stanton, on to Pyro and then to Nyx.
fn sample(now: i64) -> Vec<Ev> {
    // Where each route starts, as the game names it, and what it leads to.
    const TOUR: [(&str, &str); 22] = [
        ("Area18", "ObjectContainer_RestStop"),
        ("Baijini Point", "OOC_Stanton_3b_Wala"),
        ("Wala", "LOC_RR_S3_L1"),
        ("ARC-L1 Wide Forest Station", "OOC_Stanton_2_Crusader"),
        ("Crusader", "Orison_LOC"),
        ("Orison", "OOC_Stanton_2b_Daymar"),
        ("Daymar", "MISSION_QT_Bounty_Beacon_1"),
        ("Stanton", "OOC_Stanton_1_Hurston"),
        ("Hurston", "ObjectContainer_Lorville_City"),
        ("Lorville", "OOC_Stanton_4_Microtech"),
        ("microTech", "NewBabbage_LOC"),
        ("New Babbage", "LOC_rs_ext_stan-pyro_jp1"),
        ("Stanton Gateway", "rs_ext_pyro6_leo"),
        ("Orbituary", "pyro5d"),
        ("Fairo", "rs_ext_pyro-nyx_jp"),
        ("Pyro Gateway", "levski_all-001"),
        ("Levski", "MISSION_QT_Quantum_Beacon_2"),
        ("Nyx System", "levski_all-001"),
        ("Levski", "rs_ext_nyx-castra_jp1"),
        ("Nyx Gateway", "Area18_City_objectContainer"),
        ("Area18", "LOC_RR_S3_L5"),
        ("ARC-L5 Yellow Core Station", "Area18_City_objectContainer"),
    ];
    const SHIPS: [&str; 3] = ["DRAK_Cutlass_Black", "MISC_Prospector", "DRAK_Corsair"];
    const DAY: i64 = 86_400_000;
    const MIN: i64 = 60_000;
    let mut out = vec![];
    for (i, (from, to)) in TOUR.iter().enumerate() {
        let at = now - (TOUR.len() - i) as i64 * 6 * DAY;
        if i % 4 == 1 {
            out.push(Ev::Start { at: at - MIN });
        }
        let ship = SHIPS[i * SHIPS.len() / TOUR.len()].into();
        out.push(Ev::Route { at, from: (*from).into(), to: (*to).into(), ship });
        out.push(Ev::Arrive { at: at + 4 * MIN });
        if *to == "ObjectContainer_RestStop" {
            out.push(Ev::Seen { at: at + 9 * MIN, code: "RR_ARC_LEO".into() });
        }
        if i == 6 {
            out.push(Ev::Dead { at: at + 12 * MIN });
        }
    }
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
}
pub async fn get(State(app): State<Arc<App>>, Query(ask): Query<Ask>) -> Result<Response, StatusCode> {
    let state = app.clone();
    let mut view = tokio::task::spawn_blocking(move || state.atlas.view(&|class| incidents::ship(&state, class)))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mark = crate::fixed::mark(&view);
    if ask.seen.as_deref() == Some(&mark) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    view["mark"] = mark.into();
    Ok(Json(view).into_response())
}
pub fn start(app: Arc<App>) {
    // The ends of jumps, from the frames the displays get.
    crate::keep::task("star map jumps", app.clone(), |state| async move {
        let mut frames = state.feed.display.subscribe();
        // The distance the target was last worked out for.
        let mut aimed: Option<f64> = None;
        while frames.changed().await.is_ok() {
            let data = frames.borrow_and_update()["data"].clone();
            if !data.is_object() {
                continue;
            }
            state.atlas.trips.observe(&data, earnings::now());
            match state.atlas.trips.target(&data) {
                Target::Known(name) => *state.feed.aim.lock().unwrap() = name,
                Target::Far(whole) if aimed.is_none_or(|last| (last - whole).abs() > FIT) => {
                    aimed = Some(whole);
                    let app = state.clone();
                    let aim = tokio::task::spawn_blocking(move || app.atlas.aim(whole)).await;
                    *state.feed.aim.lock().unwrap() = aim.ok().flatten();
                    continue;
                }
                Target::Far(_) => continue,
            }
            aimed = None;
        }
    });
    if app.feed.simulated {
        return;
    }
    tokio::spawn(async move {
        // Mission runs and Career read the same folder first. This waits its turn.
        tokio::time::sleep(Duration::from_secs(40)).await;
        for turn in 0u32.. {
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let log = &game::log();
                state.atlas.live(log);
                // Old logs a batch at a time until all are read, then a look once a minute.
                if turn == 0 || state.atlas.inner.lock().unwrap().left > 0 || turn.is_multiple_of(12) {
                    state.atlas.backups(&log.with_file_name("logbackups"));
                }
            })
            .await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(name: &str) -> usize {
        MAP.by_id[name]
    }
    fn book(trips: &[Trip]) -> Book {
        Book { trips: trips.to_vec(), spots: vec![] }
    }
    fn route(at: i64, from: &str, to: &str) -> Ev {
        Ev::Route { at, from: from.into(), to: to.into(), ship: "DRAK_Corsair".into() }
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn the_map_holds_three_systems() {
        assert_eq!(MAP.systems, ["Nyx", "Pyro", "Stanton"]);
        for system in &MAP.systems {
            assert!(MAP.places.iter().any(|p| &p.system == system && p.kind == "star"), "{system}");
        }
        assert_eq!(MAP.places[id("nyx_levski")].name, "Levski");
        assert_eq!(MAP.code("Nyx_Levski"), Some(id("nyx_levski")));
        assert_eq!(MAP.code("GrimHEX").map(|p| MAP.places[p].name.as_str()), Some("Grim HEX"));
        assert_eq!(MAP.code("location_ht_a_habitation_xl_hub_001 (Devera's Square)"), None);
        assert_eq!(MAP.target("levski_all-001"), Some(id("nyx_levski")));
        // The star stands for open space, and a rest stop's name is shared.
        assert_eq!(MAP.target("nyxstar"), None);
        assert_eq!(MAP.target("ObjectContainer_RestStop"), None);
        assert_eq!(MAP.target("MISSION_QT_Bounty_Beacon_100000007022"), None);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_name_is_read_by_the_system_it_is_said_in() {
        let (nyx, pyro, stanton) = (MAP.system("Nyx"), MAP.system("Pyro"), MAP.system("Stanton"));
        assert_eq!(named("Nyx System", None, None), Spot::Space(nyx.unwrap()));
        assert_eq!(named("Stanton", None, None), Spot::Space(stanton.unwrap()));
        assert_eq!(named("Levski", None, None), Spot::Place(id("nyx_levski")));
        assert_eq!(named("Pyro Gateway", stanton, None), Spot::Place(id("rr_jp_stantonpyro")));
        assert_eq!(named("Pyro Gateway", nyx, None), Spot::Place(id("rr_jp_nyxpyro")));
        // Through the gateway: the name is no place in the old system.
        assert_eq!(named("Stanton Gateway", stanton, pyro), Spot::Place(id("rr_jp_pyrostanton")));
        assert_eq!(named("Stanton Gateway", None, None), Spot::Unknown);
        assert_eq!(named("Asteroid Cluster", None, None), Spot::Space(nyx.unwrap()));
        assert_eq!(named("Error", stanton, None), Spot::Unknown);
    }
    #[test]
    fn log_lines_are_read() {
        let rows = [
            "<2026-12-27T05:36:30.974Z> [Notice] <Join PU> address[1.2.3.4] port[64300] shard[pub_use1b_1] locationId[1] [Team_GameServices][Network]",
            "<2026-12-27T05:36:31.974Z> [Notice] <RequestLocationInventory> Player[Someone] requested inventory for Location[Nyx_Levski] [Team_CoreGameplayFeatures][Inventory]",
            "<2026-12-27T05:36:32.974Z> [Notice] <RequestLocationInventory> Player[Someone] requested inventory for Location[Nyx_Levski] [Team_CoreGameplayFeatures][Inventory]",
            "<2026-12-27T05:43:02.852Z> [Notice] <Calculate Route> [ItemNavigation][CL][20008] | NOT AUTH | AEGS_Reclaimer_Teach_1000000007023[1000000007023]|CSCItemNavigation::CalculateRoute|Projected Start Location is Levski for route to destination 100000007024 [Team_CGP4][QuantumTravel]",
            "<2026-12-27T05:43:02.853Z> [Notice] <Calculate Route> [ItemNavigation][CL][20008] | NOT AUTH | AEGS_Reclaimer_Teach_1000000007023[1000000007023]|CSCItemNavigation::CalculateRoute|Successfully calculated route to 100000007024 fuel estimate 642782.937500 [Team_CGP4][QuantumTravel]",
            "<2026-12-27T05:43:04.266Z> [Notice] <Calculate Route> [ItemNavigation][CL][20008] | NOT AUTH | AEGS_Reclaimer_Teach_1000000007023[1000000007023]|CSCItemNavigation::CalculateRoute|Projected Start Location is Levski for route to destination 100000007024 [Team_CGP4][QuantumTravel]",
            "<2026-12-27T05:57:30.677Z> [Notice] <Quantum Drive Arrived - Arrived at Final Destination> [ItemNavigation][CL][20008] | NOT AUTH | AEGS_Reclaimer_Teach_1000000007023[1000000007023]|CSCItemNavigation::OnQuantumDriveArrived|Quantum Drive has arrived at final destination [Team_CGP4][QuantumTravel]",
            "<2026-12-28T05:47:51.668Z> [Notice] <QT Replica Abort In Flight> [QuantumDrive][AbortNotice] From state: Ramp_Down LastExitReason: Interdiction Jammer Nearby ArrivalFailureFlags: 0 SpoolStatus: Complete QTStarted: 1 ElapsedSeconds: 78.267 TotalSeconds: 134.346 Powered: 1 NavTargetValid: 1 - HasAuthority: 0 Drive: 1000000007025 Vehicle: 1000000007023 [Team_CGP4][QuantumTravel]",
            "<2026-12-28T05:49:51.668Z> [Notice] <QT Replica Abort In Flight> [QuantumDrive][AbortNotice] From state: End_Travel LastExitReason: End of Journey ArrivalFailureFlags: 8 SpoolStatus: Off QTStarted: 1 ElapsedSeconds: 28.784 TotalSeconds: 28.755 Powered: 0 NavTargetValid: 1 - HasAuthority: 0 Drive: 1000000007025 Vehicle: 1000000007023 [Team_CGP4][QuantumTravel]",
            "<2026-08-05T06:16:16.923Z> [Notice] <Calculate Route> [ItemNavigation][CL][34788] | NOT AUTH | DRAK_Cutlass_Black_100000007026[100000007026]|CSCItemNavigation::CalculateRoute|Projected Start Location is Seraphim Station for route to destination MISSION_QT_Bounty_Beacon_100000007022 [Team_CGP4][QuantumTravel]",
        ];
        let mut reader = Reader::default();
        for row in rows {
            assert!(reader.wants(row.as_bytes()), "{row}");
            reader.observe(row);
        }
        let at = |text: &str| earnings::stamp(text).unwrap();
        assert_eq!(
            reader.events,
            [
                Ev::Start { at: at("2026-12-27T05:36:30.974Z") },
                Ev::Seen { at: at("2026-12-27T05:36:31.974Z"), code: "Nyx_Levski".into() },
                Ev::Route { at: at("2026-12-27T05:43:02.852Z"), from: "Levski".into(), to: "100000007024".into(), ship: "AEGS_Reclaimer_Teach".into() },
                Ev::Arrive { at: at("2026-12-27T05:57:30.677Z") },
                Ev::Cut { at: at("2026-12-28T05:47:51.668Z") },
                Ev::Route { at: at("2026-08-05T06:16:16.923Z"), from: "Seraphim Station".into(), to: "MISSION_QT_Bounty_Beacon_100000007022".into(), ship: "DRAK_Cutlass_Black".into() },
            ]
        );
        assert!(!reader.wants(b"<2026-12-27T05:36:30.974Z> [Notice] <Something Else> x"));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn jumps_join_the_places_the_log_names() {
        let (area18, baijini, levski) = (id("stanton3_area18"), id("rr_arc_leo"), id("nyx_levski"));
        let story = fold(
            vec![
                Ev::Start { at: 1 },
                // A rest stop is named only by what is seen there afterwards.
                route(10, "Area18", "ObjectContainer_RestStop"),
                Ev::Arrive { at: 20 },
                Ev::Seen { at: 30, code: "RR_ARC_LEO".into() },
                route(40, "Baijini Point", "Area18_City_objectContainer"),
                Ev::Arrive { at: 50 },
                // A beacon in open space is no place, and dying there ends the trail.
                route(60, "Area18", "MISSION_QT_Bounty_Beacon_1"),
                Ev::Arrive { at: 70 },
                Ev::Dead { at: 80 },
                Ev::Seen { at: 90, code: "Stanton3_Area18".into() },
                // Through a gateway to Nyx.
                route(100, "Area18", "LOC_rs_ext_stan-magnus_jp1"),
                Ev::Arrive { at: 110 },
                route(120, "Stanton Gateway", "levski_all-001"),
                Ev::Arrive { at: 130 },
            ],
            &Book::default(),
        );
        let ends: Vec<_> = story.legs.iter().map(|l| (l.from, l.to)).collect();
        assert_eq!(
            ends,
            [
                (Some(area18), Some(baijini)),
                (Some(baijini), Some(area18)),
                (Some(area18), None),
                (Some(area18), Some(id("rr_jp_stantonmagnus"))),
                (Some(id("rr_jp_nyxcastra")), Some(levski)),
            ]
        );
        assert_eq!(story.visits[&area18], Visit { n: 3, first: 10, last: 100, deaths: 0 });
        assert_eq!(story.visits[&baijini].n, 1);
        assert_eq!(story.deaths, 1);
        let (nyx, stanton) = (MAP.system("Nyx").unwrap(), MAP.system("Stanton").unwrap());
        assert_eq!(story.crossings, [(120, stanton, nyx)]);
        assert_eq!(story.last, Some((levski, 130)));
        assert_eq!(story.system, Some(nyx));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn the_game_names_an_end_the_log_gives_as_a_number() {
        let trips = [Trip { at: 5_000_000, to: "Levski".into(), left: None, whole: None }, Trip { at: 9_000_000, to: "Nyx I".into(), left: None, whole: None }];
        let events = vec![route(4_900_000, "Nyx System", "100000007027"), Ev::Arrive { at: 5_010_000 }];
        let story = fold(events.clone(), &book(&trips));
        assert_eq!(story.legs[0].to, Some(id("nyx_levski")));
        assert_eq!(fold(events, &Book::default()).legs[0].to, None);
    }
    #[test]
    fn a_point_lies_on_the_line_at_the_distance_left() {
        let (a, b) = ([0., 0., 0.], [100., 0., 0.]);
        assert_eq!(short_of(a, b, 40.), Some([60., 0., 0.]));
        // The game's path is a little longer than the line, so this is the start.
        assert_eq!(short_of(a, b, 101.), Some(a));
        assert_eq!(short_of(a, b, 150.), None, "set out from somewhere else");
        assert_eq!(short_of(a, a, 0.), None);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_jump_cut_short_leaves_the_player_where_it_ended() {
        let (levski, bravo, nyx1) = (id("nyx_levski"), id("transitpoint_glaciem_bravo"), id("nyx1"));
        let (home, first) = (MAP.places[levski].pos, MAP.places[bravo].pos);
        let trip = |at, to: &str, left| Trip { at, to: to.into(), left: Some(left), whole: None };
        let half = apart(home, first) / 2.;
        let middle: [f64; 3] = std::array::from_fn(|i| (home[i] + first[i]) / 2.);
        let near = |a: [f64; 3], b: [f64; 3]| assert!(apart(a, b) < 1., "{a:?} {b:?}");
        // Toward Bravo, and out half way there.
        let mut events = vec![Ev::Start { at: 1 }, route(100_000, "Levski", "100000007028"), Ev::Cut { at: 200_000 }];
        let mut trips = vec![trip(199_965, "Transit Point Glaciem Bravo", half)];
        let s = fold(events.clone(), &book(&trips));
        let out = s.out.unwrap();
        near(out.pos, middle);
        near(out.start, home);
        assert_eq!((out.from, out.to, s.last), (Some(levski), bravo, Some((levski, 100_000))));
        assert!(s.legs.is_empty(), "no jump between two places was made");
        // The next jump sets out from that point, and is cut short as well.
        events.extend([route(370_000, "Nyx", "100000007029"), Ev::Cut { at: 400_000 }]);
        let rest = apart(middle, MAP.places[nyx1].pos) / 4.;
        trips.push(trip(399_990, "Nyx I", rest));
        let out = fold(events.clone(), &book(&trips)).out.unwrap();
        near(out.start, middle);
        assert_eq!((out.from, out.to), (None, nyx1));
        assert!((apart(out.pos, MAP.places[nyx1].pos) - rest).abs() < 1.);
        // Arriving at a named place ends it. The jump cut short just before
        // does not name the end of this one.
        let done = |to: &str| fold([&events[..], &[route(410_000, "Nyx", to), Ev::Arrive { at: 430_000 }]].concat(), &book(&trips));
        assert_eq!(done("nyx1").out, None);
        assert_eq!(done("nyx1").last, Some((nyx1, 430_000)));
        let beacon = done("100000007027");
        assert_eq!((beacon.legs[0].to, beacon.out.is_some()), (None, true));
        assert!(beacon.astray && !done("nyx1").astray, "the last point is no longer where the player is");
        // After an arrival nobody named, the point is no start for a jump.
        let after = [&events[..], &[route(410_000, "Nyx", "2"), Ev::Arrive { at: 430_000 }, route(600_000, "Nyx", "1"), Ev::Cut { at: 700_000 }]].concat();
        trips.push(trip(700_000, "Levski", 5e6));
        let s = fold(after, &book(&trips));
        assert_eq!((s.out.unwrap().at, s.astray), (399_990, true));
        trips.pop();
        // Without a distance nothing is made up, and dying ends it.
        let silent = [Trip { at: 199_965, to: "Transit Point Glaciem Bravo".into(), left: None, whole: None }];
        assert_eq!(fold(events[..3].to_vec(), &book(&silent)).out, None);
        events.push(Ev::Dead { at: 500_000 });
        assert_eq!(fold(events, &book(&trips)).out, None);
    }
    #[test]
    fn the_distance_left_is_kept_when_a_jump_is_cut_short() {
        let trips = Trips::open(true);
        let frame = |state: i64, left: Option<f64>| json!({"jumpState":state,"dest":"Levski","distance":left});
        trips.observe(&frame(4, Some(9e9)), 1000);
        trips.observe(&frame(4, Some(8e9)), 2000);
        // The distance goes first, then the state.
        trips.observe(&frame(4, None), 2500);
        trips.observe(&frame(5, None), 6000);
        assert_eq!(trips.all(), [Trip { at: 2500, to: "Levski".into(), left: Some(8e6), whole: None }]);
        // What an older version saved can still be read.
        assert_eq!(serde_json::from_str::<Trip>(r#"{"at":1,"to":"Levski"}"#).unwrap().left, None);
    }
    #[test]
    fn a_jump_under_way_is_kept_when_it_ends() {
        let trips = Trips::open(true);
        let frame = |state: i64, dest: Option<&str>| json!({"jumpState":state,"dest":dest});
        trips.observe(&frame(3, Some("Levski")), 0);
        trips.observe(&frame(4, Some("Levski")), 1000);
        trips.observe(&frame(4, Some("Levski")), 60_000);
        // One frame without the state does not end it.
        trips.observe(&frame(1, None), 60_500);
        assert!(trips.all().is_empty());
        trips.observe(&frame(1, None), 64_000);
        assert_eq!(trips.all(), [Trip { at: 60_000, to: "Levski".into(), left: None, whole: None }]);
        // Most far stops have no name. The distance as the jump began tells
        // where it led, when its beginning was seen.
        let far = |left: f64| json!({"jumpState":4,"dest":null,"distance":left});
        assert_eq!(trips.target(&json!({"jumpState":3,"distance":9e9})), Target::Far(9e6));
        trips.observe(&far(9e9), 70_000);
        trips.observe(&far(2e9), 75_000);
        assert_eq!(trips.target(&far(2e9)), Target::Far(9e6));
        trips.observe(&frame(1, None), 80_000);
        assert_eq!(trips.all()[1], Trip { at: 75_000, to: "".into(), left: Some(2e6), whole: Some(9e6) });
        // First seen in the middle of a jump: nobody knows how far it is.
        let late = Trips::open(true);
        late.observe(&far(9e9), 0);
        assert_eq!(late.target(&far(9e9)), Target::Known(None));
        // A name that goes away early still counts.
        late.observe(&frame(4, Some("Levski")), 1000);
        assert_eq!(late.target(&far(9e9)), Target::Known(Some("Levski".into())));
        assert_eq!(late.target(&frame(1, None)), Target::Known(None));
    }
    #[test]
    fn a_place_named_by_the_game_counts_once_it_stays() {
        let trips = Trips::open(true);
        let frame = |state: i64, at: &str| json!({"jumpState":state,"location":at});
        let spots = |trips: &Trips| trips.told().spots.iter().map(|n| (n.at, n.name.clone())).collect::<Vec<_>>();
        trips.observe(&frame(1, "Nyx System"), 0);
        trips.observe(&frame(1, "Stanton System"), 2000);
        assert!(spots(&trips).is_empty());
        trips.observe(&frame(1, "Stanton System"), 7000);
        trips.observe(&frame(1, "Stanton System"), 20_000);
        assert_eq!(spots(&trips), [(2000, "Stanton System".into())]);
        // After a jump the same words are news again.
        trips.observe(&frame(4, "Stanton System"), 30_000);
        trips.observe(&frame(1, "Stanton System"), 40_000);
        trips.observe(&frame(1, "Stanton System"), 41_000);
        trips.observe(&frame(1, "Stanton System"), 47_000);
        assert_eq!(spots(&trips).len(), 2);
    }
    /// A real flight of 2026-12-29: out of a jump early at Levski, on to the
    /// gateway, through to Stanton and out early again.
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn the_player_is_followed_after_a_jump_cut_short() {
        let by = |name: &str, system: &str| {
            MAP.places.iter().position(|p| p.name.starts_with(name) && p.system == system).unwrap()
        };
        let (alpha, gate) = (by("People's Service Station Alpha", "Nyx"), by("Stanton Gateway", "Nyx"));
        let (out, arc, mic) = (by("Nyx Gateway", "Stanton"), by("ARC-L5", "Stanton"), by("MIC-L5", "Stanton"));
        let pos = |p: usize| MAP.places[p].pos;
        let first = apart(pos(id("nyx_levski")), pos(alpha));
        let events = vec![
            route(100_000, "Levski", "1"),
            Ev::Cut { at: 200_000 },
            // The log calls it an arrival too.
            Ev::Arrive { at: 200_221 },
            route(220_000, "Nyx", "2"),
            route(900_000, "Nyx Gateway", "3"),
            Ev::Cut { at: 1_100_000 },
            route(1_110_000, "Stanton", "4"),
        ];
        let trip = |at, to: &str, left: f64, whole: f64| Trip { at, to: to.into(), left: Some(left), whole: Some(whole) };
        let mut told = book(&[trip(199_900, "People's Service Station Alpha", first * 0.4, first)]);
        let s = fold(events[..4].to_vec(), &told);
        let drop = s.out.as_ref().unwrap().pos;
        assert!(s.legs.is_empty() && !s.astray, "no arrival");
        // On to the gateway, which the game names nowhere.
        let whole = apart(drop, pos(gate));
        told.trips.push(trip(330_000, "", 20., whole + 900.));
        let s = fold(events[..4].to_vec(), &told);
        assert_eq!((s.last, s.out, s.astray), (Some((gate, 330_000)), None, false));
        // Through the jump point.
        told.spots.push(Near { at: 600_000, name: "Stanton System".into() });
        let s = fold(events[..4].to_vec(), &told);
        assert_eq!((s.last, s.system), (Some((out, 600_000)), MAP.system("Stanton")));
        // The next jump is cut short as well, and one more leads to MIC-L5.
        let whole = apart(pos(out), pos(arc));
        told.trips.push(trip(1_099_900, "", whole / 5., whole + 1000.));
        let s = fold(events.clone(), &told);
        let cut = s.out.as_ref().unwrap();
        assert_eq!((cut.from, cut.to, s.astray), (Some(out), arc, false));
        let whole = apart(cut.pos, pos(mic));
        assert_eq!(s.end(&trip(0, "", 0., whole)), Some(mic));
        // To a beacon there is only the last point, and it says so.
        told.trips.push(trip(1_300_000, "", 0., 5e6));
        assert!(fold(events, &told).astray);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn the_simulator_shows_a_tour() {
        let atlas = Atlas::open(true);
        let view = atlas.view(&|class| class.replace('_', " "));
        assert_eq!(view["totals"]["jumps"], 22);
        assert!(view["totals"]["drawn"].as_u64().unwrap() >= 15, "{}", view["totals"]);
        assert_eq!(view["crossings"].as_array().unwrap().len(), 3);
        let places = view["places"].as_array().unwrap();
        let last = &places[view["last"]["place"].as_u64().unwrap() as usize];
        assert_eq!(last["n"], "Area18");
        // Every place stands with what it sits on.
        for p in places {
            if let Some(up) = p["a"].as_u64() {
                assert!((up as usize) < places.len());
            }
        }
        assert!(places.iter().filter(|p| p["v"].as_u64() > Some(0)).count() >= 14);
    }
    /// Reads this PC's own logs and prints the sums:
    /// `cargo test atlas::tests::local_logs -- --ignored --nocapture`.
    /// `ATLAS_OUT` names a file for the whole answer, which
    /// `scripts/atlas-check.mjs` can draw.
    #[test]
    #[ignore]
    fn local_logs() {
        let dir = Path::new("../StarCitizen/LIVE/logbackups");
        let dir = if dir.exists() { dir.to_owned() } else { Path::new("../../../../StarCitizen/LIVE/logbackups").to_owned() };
        let mut events = vec![];
        let started = std::time::Instant::now();
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let name = entry.file_name().into_string().unwrap();
            if name.starts_with("Game Build(") && name.ends_with(".log") {
                events.extend(read(&entry.path()).unwrap());
            }
        }
        events.extend(read(&dir.with_file_name("Game.log")).unwrap_or_default());
        eprintln!("{} events in {:?}", events.len(), started.elapsed());
        // Names the map does not know, which would be worth a look.
        let mut unknown: BTreeMap<String, u32> = BTreeMap::new();
        for e in &events {
            match e {
                Ev::Route { from, .. } if named(from, None, None) == Spot::Unknown && !MAP.by_name.contains_key(from) => {
                    *unknown.entry(format!("from {from}")).or_default() += 1;
                }
                Ev::Seen { code, .. } if MAP.code(code).is_none() => *unknown.entry(format!("at {code}")).or_default() += 1,
                _ => {}
            }
        }
        eprintln!("not on the map: {unknown:?}");
        let saved = Saved { reading: READING, logs: BTreeMap::from([("all".into(), events)]) };
        let atlas = Atlas { path: None, inner: Mutex::new(Inner { saved, ..Default::default() }), trips: Trips::open(true) };
        // A ship's name as the pages show it for one the Hangar does not have.
        let mut view = atlas.view(&|class| class.split_once('_').map_or(class, |c| c.1).replace('_', " "));
        view["mark"] = "local".into();
        let out = std::env::var("ATLAS_OUT").unwrap_or_default();
        if !out.is_empty() {
            fs::write(out, view.to_string()).unwrap();
        }
        let seen = view["places"].as_array().unwrap().iter().filter(|p| p["v"].as_u64() > Some(0)).count();
        eprintln!("{} places seen, {}", seen, view["totals"]);
        eprintln!("crossings {}, last {}", view["crossings"].as_array().unwrap().len(), view["last"]);
    }
}
