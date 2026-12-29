//! Deaths, game crashes and ship rentals, read from the game's own log. The log
//! names what destroyed a ship. For other deaths it names no cause, and the
//! page then says so. Everything stays on this PC, encrypted.
use crate::{App, control::Access, drivers, game, gear, earnings, memory};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// Old logs are read this far back.
const REACH: Duration = Duration::from_secs(45 * 86_400);
const MOST: usize = 100;
/// A body is handled about 30 seconds after the death, when the player returns.
const RETURN: i64 = 30_000;
const SAME: i64 = 120_000;
/// Longest wait for help that still ends in the same death.
const DOWN: i64 = 10 * 60_000;
/// The saved list as it was before the deaths of others were taken out.
const COPY: &str = ".local/incidents-before-cleanup.dpapi";
/// An empty file of this name puts those deaths back, also while Dogleg runs.
const RESTORE: &str = ".local/restore-deaths";
/// How long the pop-up stays.
const SHOW: Duration = Duration::from_secs(120);
/// A death older than this is history when Dogleg first reads it.
const FRESH: i64 = 5 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Cause {
    /// The ship around the player was destroyed.
    Ship,
    /// The log says the player was suffocating.
    Air,
    /// The oxygen reading was empty while the player was still alive.
    Oxygen,
    /// Incapacitated and not revived.
    Down,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Death {
    at: i64,
    cause: Cause,
    /// The destroyed ship's class.
    #[serde(default)]
    class: String,
    /// The game's word for why, such as "Combat".
    #[serde(default)]
    reason: String,
    #[serde(default)]
    killer: String,
    /// The game names the player as the one who did it.
    #[serde(default)]
    own: bool,
    #[serde(default)]
    place: String,
    /// The moment itself, where the telemetry gave it.
    #[serde(default)]
    exact: Option<i64>,
    /// Health and blood oxygen just before, from 0 to 1.
    #[serde(default)]
    last: Option<(f64, f64)>,
}
/// The player went down. Without a death after it, they got up again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Down {
    at: i64,
    #[serde(default)]
    place: String,
    #[serde(default)]
    last: Option<(f64, f64)>,
}
/// What the telemetry can say the moment it happens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moment {
    Down,
    Dead,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum End {
    Crash,
    Gpu,
    Memory,
    Video,
    Hang,
    /// The log stops with no goodbye and no crash report.
    Cut,
}
/// What the player was last seen doing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Scene {
    at: i64,
    ship: String,
    place: String,
    doing: String,
    game: Option<u64>,
    free: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Crash {
    /// When that run of the game began, which also names the crash.
    start: i64,
    at: i64,
    end: End,
    #[serde(default)]
    error: String,
    /// From the game's own report, in MB.
    #[serde(default)]
    game: Option<u64>,
    #[serde(default)]
    free: Option<u64>,
    /// The vehicle the player last sat in, from the log.
    #[serde(default)]
    ship: String,
    #[serde(default)]
    scene: Option<Scene>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rental {
    pub at: i64,
    pub class: String,
    pub price: i64,
    /// Days, from which of the shop's offers was taken.
    pub days: i64,
    pub shop: String,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    deaths: Vec<Death>,
    downs: Vec<Down>,
    crashes: Vec<Crash>,
    rentals: Vec<Rental>,
    read: BTreeSet<String>,
    /// Deaths of others that earlier versions counted, and whether the logs
    /// were searched for them.
    removed: Vec<Death>,
    cleaned: bool,
    scene: Option<Scene>,
}

fn quoted<'a>(row: &'a str, key: &str) -> Option<&'a str> {
    Some(row.split_once(key)?.1.split_once('\'')?.0)
}
fn boxed<'a>(row: &'a str, key: &str) -> Option<&'a str> {
    Some(row.split_once(key)?.1.split_once(']')?.0)
}
fn stamped(row: &str) -> Option<i64> {
    earnings::stamp(row.strip_prefix('<')?.split_once('>')?.0)
}
/// A name without the entity number the game adds.
pub(crate) fn bare(name: &str) -> &str {
    match name.rsplit_once('_') {
        Some((head, id)) if id.len() > 6 && id.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => name,
    }
}
struct Wreck {
    name: String,
    class: String,
    reason: String,
    killer: String,
}
/// One log, read from top to bottom.
#[derive(Default)]
struct Scan {
    start: i64,
    last: i64,
    wrecks: VecDeque<Wreck>,
    down: Option<i64>,
    air: Option<i64>,
    body: i64,
    /// The player's name and the number of their body, as the game attached it.
    me: Option<(String, String)>,
    /// When the body of somebody else was noted, with no doubt about it.
    others: Vec<i64>,
    ship: String,
    asked: Option<Rental>,
    /// The game said goodbye, or its crash handler took over.
    closed: bool,
    crashed: bool,
    end: Option<End>,
    error: String,
    game: Option<u64>,
    free: Option<u64>,
    deaths: Vec<Death>,
    rentals: Vec<Rental>,
}
impl Scan {
    /// Whether a line can matter, looked at before anything is copied.
    fn wants(row: &[u8]) -> bool {
        if !row.starts_with(b"<") {
            return !row.is_empty();
        }
        // The tag follows the time and "[Notice]", and names what happened.
        let head = &row[..row.len().min(130)];
        let within = |row: &[u8], part: &[u8]| row.windows(part.len()).any(|w| w == part);
        let has = |part: &[u8]| within(head, part);
        if has(b"<AttachmentReceived>") {
            return within(row, b" Port[Body_ItemPort]");
        }
        [
            b"<Vehicle Destroyed>".as_slice(),
            b"<[ActorState] Dead>",
            b"Added notification \"Incapacitated",
            b"CSCActorCorpseUtils",
            b"[STAMINA] Player st",
            b"Added notification \"You have ",
            b"SendRentalRequest>",
            b"RmShopFlowResponse>",
            b"FastShutdown",
        ]
        .iter()
        .any(|p| has(p))
    }
    fn observe(&mut self, row: &str) {
        let Some(at) = stamped(row) else {
            self.report(row);
            return;
        };
        if self.start == 0 {
            self.start = at;
        }
        self.last = self.last.max(at);
        if row.contains("<Vehicle Destroyed>") {
            self.wreck(row);
        } else if row.contains("<[ActorState] Dead>") {
            let zone = quoted(row, " from zone '").unwrap_or_default();
            let me = quoted(row, "] Actor '").unwrap_or_default();
            let wreck = self.wrecks.iter().rev().find(|w| w.name == zone);
            let death = Death {
                at,
                cause: Cause::Ship,
                class: wreck.map_or_else(|| bare(zone).to_owned(), |w| w.class.clone()),
                reason: wreck.map(|w| w.reason.clone()).unwrap_or_default(),
                killer: wreck.map(|w| w.killer.clone()).unwrap_or_default(),
                own: wreck.is_some_and(|w| !me.is_empty() && w.killer == me),
                place: String::new(),
                exact: None,
                last: None,
            };
            if self.deaths.last().is_none_or(|d| at - d.at > 10_000) {
                self.deaths.push(death);
            }
        } else if row.contains("Added notification \"Incapacitated") {
            self.down = Some(at);
        } else if row.contains("Player started suffocating") {
            self.air = Some(at);
        } else if row.contains("Player stopped suffocating") {
            self.air = None;
        } else if row.contains("<AttachmentReceived>") {
            // A login first attaches a stand-in, then the real body.
            if let Some((_, name, _, id, "Body_ItemPort")) = gear::attachment(row)
                && !(id.len() == 12 && id.starts_with("20000000"))
                && self.me.as_ref().is_none_or(|(me, _)| me == name)
            {
                self.me = Some((name.into(), id.into()));
            }
        } else if row.contains("CSCActorCorpseUtils") {
            match self.own_body(at, row) {
                Some(true) => self.body(at),
                Some(false) => self.others.push(at),
                None => {}
            }
        } else if let Some((joined, name)) = drivers::channel(row) {
            // Taking a seat joins the ship's channel. Leaving it comes later.
            if joined {
                self.ship = name.into();
            } else if self.ship == name {
                self.ship.clear();
            }
        } else if row.contains("SendRentalRequest>") {
            self.asked = rental(at, row);
        } else if row.contains("RmShopFlowResponse>") {
            if let Some(r) = self.asked.take()
                && row.contains(" result[Success]")
                && at - r.at < 60_000
            {
                self.rentals.push(r);
            }
        } else if row.contains("FastShutdown") {
            self.closed = true;
        }
    }
    fn wreck(&mut self, row: &str) {
        let (Some(name), Some(class)) = (quoted(row, "> Vehicle '"), quoted(row, " class '"))
        else {
            return;
        };
        self.wrecks.push_back(Wreck {
            name: name.into(),
            class: class.into(),
            reason: boxed(row, "destroyed: reason [").unwrap_or_default().into(),
            killer: bare(quoted(row, " killer '").unwrap_or_default()).into(),
        });
        if self.wrecks.len() > 40 {
            self.wrecks.pop_front();
        }
    }
    /// The game notes the body of any player who died nearby in the same way.
    /// Only the line of the body itself tells whose it is.
    fn own_body(&self, at: i64, row: &str) -> Option<bool> {
        if quoted(row, "Port Name '") != Some("Body_ItemPort") {
            return None;
        }
        let id = quoted(row, " Item '")
            .and_then(|item| item.split(" - Class(").next()?.rsplit_once('_'))
            .map(|(_, id)| id);
        if let (Some((_, mine)), Some(id)) = (&self.me, id) {
            return Some(mine == id);
        }
        // Whose it is stays open, so something must have happened to the player.
        let hurt = [self.down, self.air].into_iter().flatten().any(|t| at - t < DOWN);
        hurt.then_some(true)
    }
    /// The body's items are noted, many lines at once, as the player returns.
    fn body(&mut self, at: i64) {
        if at - std::mem::replace(&mut self.body, at) < 10_000 {
            return;
        }
        let down = self.down.take().filter(|d| at - d < DOWN);
        let air = self.air.take().filter(|a| at - a < DOWN);
        if self.deaths.last().is_some_and(|d| at - d.at < SAME) {
            return;
        }
        self.deaths.push(Death {
            at: down.or(air).unwrap_or(at - RETURN),
            cause: if air.is_some() {
                Cause::Air
            } else if down.is_some() {
                Cause::Down
            } else {
                Cause::Unknown
            },
            class: String::new(),
            reason: String::new(),
            killer: String::new(),
            own: false,
            place: String::new(),
            exact: None,
            last: None,
        });
    }
    /// The crash handler writes plain lines without a time.
    fn report(&mut self, row: &str) {
        let mb = |row: &str, unit: &str| {
            let head = row.split_once(unit)?.0;
            head.rsplit([' ', ',']).next()?.parse::<u64>().ok()
        };
        if row.starts_with("Cloud Imperium Games public crash handler") {
            self.crashed = true;
        } else if row.starts_with("Process Memory Status:") {
            self.game = mb(row, "MB working set");
        } else if row.starts_with("System Memory Status:") {
            self.free = mb(row, "MB free physical");
        } else if let Some(rest) = row.strip_prefix("Exception ") {
            self.error = rest
                .split('(')
                .next()
                .unwrap_or_default()
                .chars()
                .take(60)
                .collect();
        } else if self.crashed && row.trim_end().ends_with(": Yes") {
            let end = match row.split(':').next().unwrap_or_default() {
                "Is out of system memory" => End::Memory,
                "Is out of video memory" => End::Video,
                "Is GPU crash" => End::Gpu,
                "Is Timeout" => End::Hang,
                _ => return,
            };
            // Running out of memory explains more than the crash it causes.
            if !matches!(self.end, Some(End::Memory | End::Video)) {
                self.end = Some(end);
            }
        }
    }
    /// How this run ended, asked once it has.
    fn verdict(&self) -> Option<Crash> {
        if self.start == 0 || self.closed && !self.crashed {
            return None;
        }
        Some(Crash {
            start: self.start,
            at: self.last,
            end: if self.crashed {
                self.end.unwrap_or(End::Crash)
            } else {
                End::Cut
            },
            error: self.error.clone(),
            game: self.game,
            free: self.free,
            ship: self.ship.clone(),
            scene: None,
        })
    }
}
/// The shop offers 1, 3, 7 and 30 days, in that order. The log gives only the
/// offer's number. The prices paid so far fit: 3 days cost 2.7 and 7 days 5.25
/// times one day, which are 10% and 25% off. 30 days was never seen.
fn rental(at: i64, row: &str) -> Option<Rental> {
    let days = *[1, 3, 7, 30].get(boxed(row, " offering[")?.parse::<usize>().ok()?)?;
    let price = boxed(row, " client_price[")?.parse::<f64>().ok()?.round() as i64;
    // The free loans at an expo have a term of their own, which is not logged.
    (price > 0).then(|| Rental {
        at,
        class: boxed(row, " itemName[").unwrap_or_default().into(),
        price,
        days,
        shop: boxed(row, " shopName[")
            .unwrap_or_default()
            .trim_start_matches("SCShop_")
            .replace('_', " "),
    })
}
fn scan(path: &Path) -> std::io::Result<Scan> {
    let mut file = BufReader::with_capacity(1 << 20, fs::File::open(path)?);
    let (mut row, mut out) = (vec![], Scan::default());
    let mut tail = vec![];
    loop {
        row.clear();
        if file.read_until(b'\n', &mut row)? == 0 {
            break;
        }
        if out.start == 0 || Scan::wants(&row) {
            out.observe(String::from_utf8_lossy(&row).trim_end());
        }
        if row.starts_with(b"<") {
            std::mem::swap(&mut tail, &mut row);
        }
    }
    // The last line with a time says when the run ended, whatever it tells.
    if let Some(at) = stamped(&String::from_utf8_lossy(&tail)) {
        out.last = out.last.max(at);
    }
    Ok(out)
}

/// "PU_Pilots-Vanduul-Pilot_Light" as the page says it.
pub(crate) fn who(killer: &str) -> String {
    if killer.starts_with("AIModule") {
        return "an automated defense".into();
    }
    let Some(rest) = killer.strip_prefix("PU_") else {
        // A player, or a vehicle class, which begins with its maker's letters.
        // The public version names no other player: the game's terms give a
        // tool the player's own data only.
        let maker = killer.split_once('_').is_some_and(|(maker, _)| {
            (3..=4).contains(&maker.len()) && maker.bytes().all(|b| b.is_ascii_uppercase())
        });
        if !cfg!(feature = "owner") && !(maker && crate::ship_models::valid(killer)) {
            return "another player".into();
        }
        return if crate::ship_models::valid(killer) && killer.contains('_') {
            killer.replace('_', " ")
        } else {
            killer.into()
        };
    };
    let skip = ["Pilots", "Light", "Medium", "Heavy", "NPC", "Enemy"];
    let mut words: Vec<String> = vec![];
    for w in rest
        .split(['-', '_'])
        .filter(|w| !skip.contains(w) && !w.is_empty())
    {
        let mut plain = String::new();
        for c in w.chars() {
            if c.is_uppercase() && plain.chars().last().is_some_and(char::is_lowercase) {
                plain.push(' ');
            }
            plain.push(c);
        }
        words.push(plain);
    }
    format!("{} (NPC)", words.join(" "))
}
/// Why a ship was destroyed, from the game's word for it and who did it.
pub(crate) fn why(reason: &str, by: Option<&str>, own: bool) -> String {
    let named = |s: &str| match by {
        Some(by) => format!("{s} The game names {by}."),
        None if own => format!("{s} The game names you as the cause."),
        None => s.to_owned(),
    };
    match reason {
        "Combat" => match by {
            Some(by) => format!("Shot down by {by}."),
            None => named("Lost in combat."),
        },
        "Collision" => named("It hit something."),
        "SelfDestruct" => named("It self-destructed."),
        "ShipItemCritical" => named("One of its own parts failed."),
        "BoundaryViolation" => "It left the allowed area.".into(),
        "Hazard" => named("The surroundings destroyed it."),
        "GameRules" => "The game removed it.".into(),
        _ => named("The game gives no reason."),
    }
}
impl Death {
    /// Known only from a body in the log. The telemetry did not see it.
    fn guess(&self) -> bool {
        self.cause != Cause::Ship && self.exact.is_none()
    }
    /// Whether the log means this death too. It dates a death on foot by when
    /// the player went down, or half a minute before they are back.
    fn same(&self, log: &Death) -> bool {
        (self.at - log.at).abs() < 45_000
            || log.cause != Cause::Ship && self.exact.is_some_and(|at| (at - DOWN..at + SAME).contains(&log.at))
    }
    /// Title, what is known, and where that comes from.
    fn tell(&self, ship: &str) -> (String, String, &'static str) {
        let log = "From the game log";
        match self.cause {
            Cause::Ship => {
                let by = (!self.killer.is_empty() && !self.own).then(|| who(&self.killer));
                let why = why(&self.reason, by.as_deref(), self.own);
                (format!("Your {ship} was destroyed"), why, log)
            }
            Cause::Air => (
                "You suffocated".into(),
                "You ran out of air to breathe.".into(),
                log,
            ),
            Cause::Oxygen => (
                "You suffocated".into(),
                "Your oxygen reading was empty before you died.".into(),
                "Worked out from your oxygen reading",
            ),
            Cause::Down => (
                "You died of your injuries".into(),
                "You were incapacitated and not revived in time.".into(),
                "The game log does not say who or what did it",
            ),
            Cause::Unknown => (
                "You died".into(),
                "The game recorded no cause.".into(),
                "The game log only shows that you came back in a new body",
            ),
        }
    }
}
/// What a frame says the player is doing.
fn doing(d: &Value) -> String {
    match d["movement"].as_str() {
        Some("On foot") => return "On foot".into(),
        Some("EVA") => return "Floating outside (EVA)".into(),
        _ => {}
    }
    let mut out = match (d["jumpState"].as_i64(), d["dest"].as_str()) {
        (Some(4), Some(to)) if !to.is_empty() => format!("In quantum travel to {to}"),
        (Some(4), _) => "In quantum travel".into(),
        (Some(3), _) => "Spooling for quantum travel".into(),
        _ if d["landed"] == true => "Landed".into(),
        _ => match d["operator"].as_i64() {
            Some(6) => "Scanning".into(),
            Some(7) => "Mining".into(),
            Some(9) => "Refueling".into(),
            Some(11) => "Salvaging".into(),
            _ if d["speed"].is_null() => "Seated".into(),
            _ => "Flying".to_owned(),
        },
    };
    if d["underFire"] == true {
        out.push_str(", under fire");
    }
    out
}

#[derive(Default)]
struct Inner {
    book: Book,
    dirty: bool,
    popup: Option<(Instant, Value)>,
    /// Time, blood oxygen and health, one a second for the last minutes.
    air: VecDeque<(i64, f64, f64)>,
}
pub struct Incidents {
    path: Option<String>,
    inner: Mutex<Inner>,
    /// Gear left in a ship, as a pop-up.
    gear: Mutex<Option<(Instant, Value)>>,
    /// A ship with new parts that are not insured, the same way.
    parts: Mutex<Option<(Instant, Value)>>,
    pub memory: memory::Memory,
}
impl Incidents {
    pub fn open(mock: bool) -> Self {
        if mock {
            let now = earnings::now();
            return Self {
                path: None,
                inner: Mutex::new(Inner {
                    book: sample(now),
                    ..Default::default()
                }),
                gear: Default::default(),
                parts: Default::default(),
                memory: memory::Memory::sample(now),
            };
        }
        let path = ".local/incidents-live.dpapi".to_owned();
        Self {
            inner: Mutex::new(Inner {
                book: earnings::load(&path),
                ..Default::default()
            }),
            path: Some(path),
            gear: Default::default(),
            parts: Default::default(),
            memory: Default::default(),
        }
    }
    /// One frame of play, so a death or a crash has its surroundings.
    pub fn observe(&self, d: &Value, at: i64) {
        let inner = &mut *self.inner.lock().unwrap();
        if inner.air.back().is_none_or(|p| at - p.0 >= 1000)
            && let (Some(air), Some(health)) = (d["oxygen"].as_f64(), d["vitalHealth"].as_f64())
        {
            inner.air.push_back((at, air, health));
            while inner.air.front().is_some_and(|p| at - p.0 > DOWN + SAME) {
                inner.air.pop_front();
            }
        }
        let text = |k: &str| d[k].as_str().unwrap_or_default().to_owned();
        let scene = inner.book.scene.get_or_insert_default();
        if at - scene.at >= 1000 || at < scene.at {
            let brief = self.memory.brief();
            *scene = Scene {
                at,
                ship: text("ship"),
                place: text("location"),
                doing: doing(d),
                game: brief.and_then(|b| b.0),
                free: brief.map(|b| b.1),
            };
        }
    }
    /// The telemetry says it as it happens. The log names a death on foot only
    /// once the player is back, about half a minute later.
    pub fn moment(&self, what: Moment, d: &Value, at: i64) {
        let inner = &mut *self.inner.lock().unwrap();
        // The readings of a living player. They end at nothing for the dead.
        let last = inner.air.iter().rev().find(|(t, _, health)| *t <= at && at - t < 30_000 && *health > 0.02);
        let last = last.map(|(_, air, health)| (*health, *air));
        let place = d["location"].as_str().filter(|p| !p.is_empty()).map(str::to_owned);
        let place = place.or_else(|| inner.book.scene.as_ref().map(|s| s.place.clone())).unwrap_or_default();
        if what == Moment::Down {
            if inner.book.downs.last().is_none_or(|x| at - x.at > 10_000) {
                inner.book.downs.push(Down { at, place, last });
                let extra = inner.book.downs.len().saturating_sub(MOST);
                inner.book.downs.drain(..extra);
                inner.dirty = true;
            }
            return;
        }
        if let Some(x) = inner.book.deaths.iter_mut().rev().find(|x| (x.at - at).abs() < 10_000) {
            // The log was first, as with a ship that is destroyed.
            if x.exact.is_none() {
                (x.exact, x.last) = (Some(at), last);
                inner.dirty = true;
            }
            return;
        }
        let dry = inner.air.iter().filter(|(t, air, health)| (at - 60_000..=at).contains(t) && *air < 0.05 && *health > 0.02).count() >= 3;
        let down = inner.book.downs.last().is_some_and(|x| (0..DOWN).contains(&(at - x.at)));
        let cause = if dry { Cause::Oxygen } else if down { Cause::Down } else { Cause::Unknown };
        let (class, reason, killer) = Default::default();
        let new = Death { at, cause, class, reason, killer, own: false, place, exact: Some(at), last };
        inner.popup = Some((Instant::now(), pair(&new, &|c| c.to_owned())));
        inner.book.deaths.push(new);
        inner.dirty = true;
    }
    /// Keep what a log told. `live` is the log of the running game.
    fn take(
        &self,
        deaths: &[Death],
        rentals: &[Rental],
        live: Option<i64>,
        name: &dyn Fn(&str) -> String,
    ) {
        let inner = &mut *self.inner.lock().unwrap();
        for d in deaths {
            // A death read again, or read earlier with less behind it.
            if let Some(x) = inner.book.deaths.iter_mut().find(|x| x.same(d)) {
                // The telemetry was first. The log can know more of the cause.
                if x.exact.is_some() && matches!(x.cause, Cause::Unknown | Cause::Down) && matches!(d.cause, Cause::Ship | Cause::Air) {
                    *x = Death { at: x.at, place: x.place.clone(), exact: x.exact, last: x.last, ..d.clone() };
                    let x = x.clone();
                    if live.is_some_and(|now| now - x.at < FRESH) {
                        inner.popup = Some((Instant::now(), pair(&x, name)));
                    }
                    inner.dirty = true;
                }
                continue;
            }
            let mut d = d.clone();
            if let Some(now) = live.filter(|now| now - d.at < FRESH) {
                // Blood oxygen also ends at nothing for the dead, so only
                // readings of a living player count.
                let dry = inner.air.iter().filter(|(at, air, health)| {
                    (d.at - 60_000..=d.at).contains(at) && *air < 0.05 && *health > 0.02
                });
                if matches!(d.cause, Cause::Down | Cause::Unknown) && dry.count() >= 3 {
                    d.cause = Cause::Oxygen;
                }
                if let Some(s) = inner
                    .book
                    .scene
                    .as_ref()
                    .filter(|s| (s.at - d.at).abs() < SAME)
                {
                    d.place = s.place.clone();
                }
                inner.popup = Some((Instant::now(), pair(&d, name)));
                tracing::info!(cause=?d.cause, "death noted");
                let _ = now;
            }
            inner.book.deaths.push(d);
            inner.dirty = true;
        }
        for r in rentals {
            if !inner.book.rentals.contains(r) {
                inner.book.rentals.push(r.clone());
                inner.dirty = true;
            }
        }
        inner.book.deaths.sort_by_key(|d| d.at);
        inner.book.rentals.sort_by_key(|r| r.at);
        let extra = inner.book.deaths.len().saturating_sub(MOST);
        inner.book.deaths.drain(..extra);
    }
    fn crash(&self, mut c: Crash) {
        let inner = &mut *self.inner.lock().unwrap();
        if inner.book.crashes.iter().any(|x| x.start == c.start) {
            return;
        }
        // The last frames can come a little after the last line of the log.
        c.scene = inner
            .book
            .scene
            .clone()
            .filter(|s| (c.at - 180_000..=c.at + 120_000).contains(&s.at));
        inner.book.crashes.push(c);
        inner.book.crashes.sort_by_key(|c| c.start);
        let extra = inner.book.crashes.len().saturating_sub(MOST);
        inner.book.crashes.drain(..extra);
        inner.dirty = true;
    }
    fn backups(&self, dir: &Path, name: &dyn Fn(&str) -> String) {
        let Ok(files) = fs::read_dir(dir) else { return };
        let mut fresh: Vec<_> = {
            let inner = self.inner.lock().unwrap();
            files
                .flatten()
                .filter(|f| {
                    let file = f.file_name().to_string_lossy().into_owned();
                    let age = f
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok());
                    // The game may still be copying a file this young.
                    age.is_some_and(|a| a.as_secs() > 30 && a < REACH)
                        && file.starts_with("Game Build(")
                        && file.ends_with(".log")
                        && !inner.book.read.contains(&file)
                })
                .collect()
        };
        fresh.sort_by_key(|f| f.metadata().and_then(|m| m.modified()).ok());
        for f in fresh {
            let Ok(s) = scan(&f.path()) else { continue };
            self.take(&s.deaths, &s.rentals, None, name);
            if let Some(c) = s.verdict() {
                self.crash(c);
            }
            let mut inner = self.inner.lock().unwrap();
            inner
                .book
                .read
                .insert(f.file_name().to_string_lossy().into_owned());
            inner.dirty = true;
        }
    }
    /// Earlier versions took every body for the player's own. Once, the logs
    /// that are still there are read again, and a death that rests on a body
    /// stays only where they show it was the player's.
    fn clean(&self, dir: &Path, current: &Path) {
        let oldest = {
            let mut inner = self.inner.lock().unwrap();
            if inner.book.cleaned {
                return;
            }
            let oldest = inner.book.deaths.iter().filter(|d| d.guess()).map(|d| d.at).min();
            let Some(oldest) = oldest else {
                (inner.book.cleaned, inner.dirty) = (true, true);
                return;
            };
            oldest
        };
        let Ok(files) = fs::read_dir(dir) else { return };
        let late = |f: &fs::DirEntry| {
            let age = f.metadata().and_then(|m| m.modified()).ok()?;
            let at = age.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some(at.as_millis() as i64 >= oldest)
        };
        let old = files.flatten().filter(|f| {
            let file = f.file_name().to_string_lossy().into_owned();
            file.starts_with("Game Build(") && file.ends_with(".log") && late(f).unwrap_or(true)
        });
        let logs: Vec<_> = old.map(|f| f.path()).chain([current.to_owned()]).map(|f| scan(&f)).collect();
        // A log that can't be read now could hold a real death. Next start.
        let Ok(logs): std::io::Result<Vec<_>> = logs.into_iter().collect() else { return };
        // The list as it was comes first. Without it nothing changes.
        if let Some(path) = &self.path
            && !Path::new(COPY).exists()
            && let Err(e) = fs::copy(path, COPY)
        {
            tracing::warn!(error=%e, "Incidents not copied, so nothing was removed");
            return;
        }
        let (others, unsure) = self.remove_others(&logs);
        tracing::info!(others, unsure, "false deaths taken out of Incidents");
    }
    /// How many were the body of somebody else, and how many nothing confirms.
    fn remove_others(&self, logs: &[Scan]) -> (usize, usize) {
        let inner = &mut *self.inner.lock().unwrap();
        let own = |d: &Death| logs.iter().any(|s| s.deaths.iter().any(|x| (x.at - d.at).abs() < SAME));
        let other = |d: &Death| logs.iter().any(|s| s.others.iter().any(|t| (t - RETURN - d.at).abs() < 2000));
        let read = |d: &Death| logs.iter().any(|s| (s.start..=s.last).contains(&d.at));
        // After a fall or without air a death is likely, so a lost log is no
        // reason to doubt it. A log that is there and shows none is.
        let (out, keep): (Vec<_>, Vec<_>) = inner.book.deaths.drain(..).partition(|d| {
            d.guess() && !own(d) && (matches!(d.cause, Cause::Unknown | Cause::Oxygen) || read(d))
        });
        let others = out.iter().filter(|d| other(d)).count();
        let count = (others, out.len() - others);
        inner.book.deaths = keep;
        inner.book.removed.extend(out);
        (inner.book.cleaned, inner.dirty) = (true, true);
        count
    }
    fn put_back(&self) -> usize {
        let inner = &mut *self.inner.lock().unwrap();
        let back = std::mem::take(&mut inner.book.removed);
        let count = back.len();
        inner.book.deaths.extend(back);
        inner.book.deaths.sort_by_key(|d| d.at);
        inner.dirty = true;
        count
    }
    fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        // One save at a time, and the book free while the disk works: every
        // frame that goes to a display asks it something.
        static SAVING: Mutex<()> = Mutex::new(());
        let _one = SAVING.lock().unwrap();
        let text = {
            let mut inner = self.inner.lock().unwrap();
            let text = serde_json::to_vec(&inner.book)?;
            inner.dirty = false;
            text
        };
        earnings::store(path, text).inspect_err(|_| self.inner.lock().unwrap().dirty = true)
    }
    /// What goes to every display along with a frame.
    pub fn attach(&self, frame: &mut Value, control: bool) {
        if !frame.is_object() {
            return;
        }
        let warning = self.memory.warning();
        if !warning.is_null() {
            frame["memory"] = warning;
        }
        let mut gear = self.gear.lock().unwrap();
        gear.take_if(|g| g.0.elapsed() > SHOW);
        let mut parts = self.parts.lock().unwrap();
        parts.take_if(|p| p.0.elapsed() > SHOW);
        // One shows at a time, the newest.
        if let Some((since, card)) = gear.iter().chain(&*parts).max_by_key(|c| c.0) {
            frame["gear"] = card.clone();
            frame["gear"]["age"] = json!(since.elapsed().as_secs());
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.popup.as_ref().is_some_and(|p| p.0.elapsed() > SHOW) {
            inner.popup = None;
        }
        if let Some((since, card)) = &inner.popup {
            let mut card = card.clone();
            let plain = card["plain"].take();
            frame["death"] = if control || plain.is_null() { card } else { plain };
            if let Some(fields) = frame["death"].as_object_mut() {
                fields.remove("plain");
            }
            frame["death"]["age"] = json!(since.elapsed().as_secs());
        }
    }
    /// The reminder that a ship is not insured as it is now, or none.
    pub fn uninsured(&self, card: Option<Value>) {
        let mut parts = self.parts.lock().unwrap();
        match card {
            Some(card) if parts.as_ref().is_none_or(|p| p.1["id"] != card["id"]) => *parts = Some((Instant::now(), card)),
            Some(_) => {}
            None => *parts = None,
        }
    }
    /// The reminder of gear left in a ship, or none. An example stays its time.
    pub fn remind(&self, card: Option<Value>) {
        let mut gear = self.gear.lock().unwrap();
        match card {
            Some(card) if gear.as_ref().is_none_or(|g| g.1["id"] != card["id"]) => *gear = Some((Instant::now(), card)),
            Some(card) => drop(gear.as_mut().map(|g| g.1 = card)),
            None => gear.take_if(|g| !g.1["id"].as_str().is_some_and(|id| id.starts_with("example"))).map_or((), drop),
        }
    }
    /// Ships destroyed with the player aboard: class, when, why and where.
    /// Who did it stays out.
    pub fn losses(&self) -> Vec<(String, Value)> {
        let inner = self.inner.lock().unwrap();
        let lost = inner.book.deaths.iter().rev().filter(|d| d.cause == Cause::Ship && !d.class.is_empty());
        lost.map(|d| (d.class.clone(), json!({"at":d.at,"reason":d.reason,"place":d.place}))).collect()
    }
    pub fn rentals(&self) -> Vec<Rental> {
        self.inner.lock().unwrap().book.rentals.clone()
    }
    fn view(&self, name: &dyn Fn(&str) -> String) -> Value {
        let inner = self.inner.lock().unwrap();
        let deaths = inner.book.deaths.iter().rev().map(|d| death(d, name));
        // Down and not dead after it.
        let end = |x: &Down| inner.book.downs.iter().map(|y| y.at).find(|y| *y > x.at).unwrap_or(i64::MAX).min(x.at + DOWN);
        let died = |x: &Down| inner.book.deaths.iter().any(|d| (x.at - 10_000..end(x)).contains(&d.exact.unwrap_or(d.at)));
        let downs = inner.book.downs.iter().rev().filter(|x| !died(x)).map(|x| {
            json!({"id":x.at,"title":"You were knocked down","detail":format!("You got back up.{}", state(x.last)),
                "basis":"The game's telemetry, to the second","place":x.place})
        });
        let crashes: Vec<_> = inner.book.crashes.iter().rev().collect();
        json!({
            "deaths":deaths.collect::<Vec<_>>(),
            "downs":downs.collect::<Vec<_>>(),
            "crashes":crashes,
            "memory":self.memory.view(earnings::now()),
        })
    }
}
fn state(last: Option<(f64, f64)>) -> String {
    let part = |x: f64| (x.clamp(0., 1.) * 100.).round();
    last.map(|(health, air)| format!(" Just before: health {}%, blood oxygen {}%.", part(health), part(air))).unwrap_or_default()
}
fn death(d: &Death, name: &dyn Fn(&str) -> String) -> Value {
    let (title, detail, basis) = d.tell(&name(&d.class));
    let basis = match (d.exact, d.cause) {
        // That sentence is about how late the log is.
        (Some(_), Cause::Unknown) => "The game's telemetry gives the moment, nothing gives the cause",
        _ => basis,
    };
    json!({"id":d.at,"at":d.exact.unwrap_or(d.at),"title":title,"detail":format!("{detail}{}", state(d.last)),"basis":basis,"place":d.place})
}
/// The pop-up of a death. Another player's name stays on this PC, so a display
/// without the control role gets the same news without it.
fn pair(d: &Death, name: &dyn Fn(&str) -> String) -> Value {
    let mut card = death(d, name);
    if !d.killer.is_empty() && !d.killer.starts_with("PU_") && !d.killer.starts_with("AIModule") {
        card["plain"] = death(&Death { killer: String::new(), ..d.clone() }, name);
    }
    card
}
/// A ship's name as the Hangar has it, or its class without the maker.
pub fn ship(app: &App, class: &str) -> String {
    app.hangar
        .lookup("", class)
        .map(|s| s.0)
        .unwrap_or_else(|| {
            let plain = class
                .split_once('_')
                .map_or(class, |c| c.1)
                .replace('_', " ");
            if plain.is_empty() {
                "ship".into()
            } else {
                plain
            }
        })
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    /// Show an example of the pop-up on every display.
    Sample,
    /// The same for the reminder of gear left in a ship.
    Gear,
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Json(app.feed.incidents.view(&|class| ship(&app, class))))
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<StatusCode, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if matches!(edit, Edit::Gear) {
        app.feed.incidents.remind(Some(json!({"id":format!("example{}", earnings::now()),
            "title":"You left gear in another Clipper","text":"2 Backpack, Rifle","note":"An example, nothing was left"})));
        app.feed.display.send_modify(|_| {});
        return Ok(StatusCode::NO_CONTENT);
    }
    let example = sample(earnings::now())
        .deaths
        .pop()
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut card = death(&example, &|class| ship(&app, class));
    card["basis"] = json!("An example, not a real death");
    app.feed.incidents.inner.lock().unwrap().popup = Some((Instant::now(), card));
    app.feed.display.send_modify(|_| {});
    Ok(StatusCode::NO_CONTENT)
}

/// The log of the running game, read as it grows.
#[derive(Default)]
struct Tail {
    tag: String,
    offset: u64,
    scan: Scan,
    judged: bool,
}
impl Tail {
    fn follow(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        let mut file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        if len < 128 {
            return Ok(());
        }
        let tag = drivers::header(&mut file)?;
        if self.tag != tag || self.offset > len {
            *self = Self {
                tag,
                ..Default::default()
            };
        }
        while self.offset < len {
            file.seek(SeekFrom::Start(self.offset))?;
            let mut buf = vec![];
            (&mut file)
                .take((len - self.offset).min(4 << 20))
                .read_to_end(&mut buf)?;
            let Some(last) = buf.iter().rposition(|c| *c == b'\n') else {
                break;
            };
            for row in buf[..last].split(|c| *c == b'\n') {
                if self.scan.start == 0 || Scan::wants(row) {
                    self.scan.observe(String::from_utf8_lossy(row).trim_end());
                }
            }
            let timed = buf[..last]
                .split(|c| *c == b'\n')
                .rev()
                .find(|r| r.starts_with(b"<"));
            if let Some(at) = timed.and_then(|r| stamped(&String::from_utf8_lossy(r))) {
                self.scan.last = self.scan.last.max(at);
            }
            self.offset += last as u64 + 1;
        }
        Ok(())
    }
}
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    // A thread of its own: it reads files and asks Windows, and waits a lot.
    // Started again after a fault, it reads the log from its top, as it does
    // after a start of the server. What it finds there again is known.
    crate::keep::thread("crash and death watch", move || {
        let me = &app.feed.incidents;
        let name = |class: &str| ship(&app, class);
        let dir = game::old_logs();
        let mut tail = Tail::default();
        let mut gone = 0;
        for turn in 0u64.. {
            // The current log comes first, then the older ones once a minute.
            let _ = tail.follow(&game::log());
            me.take(
                &tail.scan.deaths,
                &tail.scan.rentals,
                Some(earnings::now()),
                &name,
            );
            if turn == 0 {
                me.clean(&dir, &game::log());
            }
            if turn.is_multiple_of(5) && Path::new(RESTORE).exists() && fs::remove_file(RESTORE).is_ok() {
                tracing::info!(count = me.put_back(), "removed deaths put back");
            }
            if turn.is_multiple_of(5) {
                let look = memory::look();
                gone = if look.running { 0 } else { gone + 1 };
                me.memory.note(look, earnings::now());
            }
            // Only a game that is gone has ended. A crash report settles it.
            if !tail.judged && gone >= 3 && tail.scan.start != 0 {
                tail.judged = true;
                if let Some(c) = tail.scan.verdict() {
                    me.crash(c);
                }
            }
            if turn % 60 == 1 {
                me.backups(&dir, &name);
            }
            // The scene is worth a write now and then, in case the PC goes down.
            let dirty = me.inner.lock().unwrap().dirty;
            if (dirty || turn.is_multiple_of(30) && gone == 0)
                && let Err(e) = me.save()
            {
                tracing::warn!(error=%e, "Incidents not saved");
            }
            if turn.is_multiple_of(10)
                && let Err(e) = app.feed.range.save()
            {
                tracing::warn!(error=%e, "Fuel range not saved");
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}
/// What the simulator shows. All of it is made up.
fn sample(now: i64) -> Book {
    let hour = 3_600_000;
    let lost = |at, cause, reason: &str, killer: &str| Death {
        at,
        cause,
        class: if cause == Cause::Ship {
            "RSI_Aurora_Mk2".into()
        } else {
            String::new()
        },
        reason: reason.into(),
        killer: killer.into(),
        own: false,
        place: "Stanton / microTech".into(),
        exact: None,
        last: None,
    };
    Book {
        deaths: vec![
            lost(now - 50 * hour, Cause::Unknown, "", ""),
            Death {
                exact: Some(now - 26 * hour + 40_000),
                last: Some((0.12, 0.97)),
                ..lost(now - 26 * hour, Cause::Down, "", "")
            },
            lost(
                now - 3 * hour,
                Cause::Ship,
                "Combat",
                "PU_Pilots-Vanduul-Pilot_Light",
            ),
        ],
        downs: vec![Down { at: now - 40 * hour, place: "Nyx / Levski".into(), last: Some((0.31, 0.9)) }],
        crashes: vec![Crash {
            start: now - 30 * hour,
            at: now - 28 * hour,
            end: End::Crash,
            error: "EXCEPTION_ACCESS_VIOLATION".into(),
            game: Some(28_072),
            free: Some(19_032),
            ship: "Aurora Mk II".into(),
            scene: Some(Scene {
                at: now - 28 * hour,
                ship: "Aurora Mk II".into(),
                place: "Stanton / microTech".into(),
                doing: "In quantum travel to Port Tressler".into(),
                game: Some(28_072),
                free: Some(19_032),
            }),
        }],
        rentals: vec![Rental {
            at: now - 5 * 24 * hour,
            class: "ESPR_Prowler_Utility".into(),
            price: 1750000,
            days: 7,
            shop: "Levski ShipRentals Teachs".into(),
        }],
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(rows: &[&str]) -> Scan {
        let mut s = Scan::default();
        for r in rows {
            assert!(Scan::wants(r.as_bytes()), "{r}");
            s.observe(r);
        }
        s
    }
    const WRECK: &str = "<2026-12-23T06:56:17.762Z> [Notice] <Vehicle Destroyed> Vehicle 'ANVL_Hornet_F7C_Mk2_1000000007038' [1000000007038] class 'ANVL_Hornet_F7C_Mk2' (owner player [200000000001], driver [0]) destroyed: reason [Combat] level [0] -> [2] flags [4066] killer 'PU_Pilots-Vanduul-Pilot_Light_1000000007039' [1000000007039] authority [0] [Team_CGP4][Vehicle]";
    const DEAD: &str = "<2026-12-23T06:56:17.855Z> [Notice] <[ActorState] Dead> [ACTOR STATE][CSCActorControlStateDead::PrePhysicsUpdate] Actor 'Sample' [200000000001] ejected from zone 'ANVL_Hornet_F7C_Mk2_1000000007038' [1000000007038] to zone 'glaciemring_segment_mission_genrl_001-018' [1] due to previous zone being in a destroyed vehicle with detached interior. [Team_ActorFeatures][Actor]";
    const BODY: &str = "<2026-12-23T06:56:47.824Z> [Notice] <Adding non kept item [CSCActorCorpseUtils::PopulateItemPortForItemRecoveryEntitlement]> Item 'body_01_noMagicPocket_900000000001 - Class(body_01_noMagicPocket) - Context(Streamable Runtime-spawned) - Socpak()', Recorded data is: Port Name 'Body_ItemPort', Class GUID: '00000000-0000-0000-0000-000000000000', KeptId: '900000000001' [Team_CoreGameplayFeatures][Unknown]";
    const MINE: &str = "<2026-12-23T05:26:48.466Z> [Notice] <AttachmentReceived> Player[Sample] Attachment[body_01_noMagicPocket_900000000001, body_01_noMagicPocket, 900000000001] Status[persistent] Port[Body_ItemPort] Elapsed[91.063393] [Team_CoreGameplayFeatures][Inventory]";
    const HURT: &str = "<2026-12-23T06:56:12.000Z> [Notice] <SHUDEvent_OnNotification> Added notification \"Incapacitated: While incapacitated, ask others\" [10] to queue. New queue size: 1";
    #[test]
    fn the_telemetry_gives_the_moment_and_the_log_the_cause() {
        let me = Incidents { path: None, inner: Default::default(), ..Incidents::open(true) };
        let t = earnings::now();
        let frame = |health: f64| json!({"oxygen":0.9,"vitalHealth":health,"location":"Levski"});
        let name = |c: &str| c.to_owned();
        let log = |at, cause, class: &str| Death {
            at, cause, class: class.into(), reason: "Combat".into(), killer: String::new(), own: false, place: String::new(), exact: None, last: None,
        };
        me.observe(&frame(0.34), t - 100_000);
        // Down, and up again.
        me.moment(Moment::Down, &frame(0.), t - 99_000);
        let view = me.view(&name);
        assert_eq!(view["downs"][0]["detail"], "You got back up. Just before: health 34%, blood oxygen 90%.");
        // Down once more, and dead. The log dates it by the fall.
        me.observe(&frame(0.2), t - 61_000);
        me.moment(Moment::Down, &frame(0.), t - 60_000);
        me.moment(Moment::Dead, &frame(0.), t - 1000);
        me.take(&[log(t - 60_000, Cause::Down, "")], &[], Some(t), &name);
        let view = me.view(&name);
        assert_eq!((view["deaths"].as_array().unwrap().len(), view["downs"].as_array().unwrap().len()), (1, 1), "only the last fall ended in the death");
        assert_eq!((view["deaths"][0]["at"].as_i64(), &view["deaths"][0]["title"]), (Some(t - 1000), &json!("You died of your injuries")));
        // A ship blows up: the log adds what the telemetry cannot know.
        me.moment(Moment::Dead, &frame(0.), t + 400_000);
        me.take(&[log(t + 400_100, Cause::Ship, "DRAK_Corsair")], &[], Some(t + 400_200), &name);
        let view = me.view(&name);
        assert_eq!(view["deaths"].as_array().unwrap().len(), 2);
        assert_eq!((&view["deaths"][0]["title"], view["deaths"][0]["at"].as_i64()), (&json!("Your DRAK_Corsair was destroyed"), Some(t + 400_000)));
        // The log first, then the telemetry.
        me.take(&[log(t + 900_000, Cause::Ship, "DRAK_Cutter")], &[], Some(t + 900_100), &name);
        me.moment(Moment::Dead, &frame(0.), t + 900_300);
        assert_eq!(me.view(&name)["deaths"][0]["at"].as_i64(), Some(t + 900_300));
        assert_eq!(me.view(&name)["deaths"].as_array().unwrap().len(), 3);
    }
    #[test]
    fn shot_down() {
        let s = read(&[MINE, WRECK, DEAD, BODY, BODY]);
        assert_eq!(s.deaths.len(), 1);
        let (title, detail, _) = s.deaths[0].tell("F7C Hornet Mk II");
        assert_eq!(title, "Your F7C Hornet Mk II was destroyed");
        assert_eq!(detail, "Shot down by Vanduul Pilot (NPC).");
        // The game can name the player for a ship lost in a fight.
        let own = WRECK.replace("PU_Pilots-Vanduul-Pilot_Light_1000000007039", "Sample");
        let s = read(&[&own, DEAD]);
        assert!(s.deaths[0].own);
        assert_eq!(
            s.deaths[0].tell("X").1,
            "Lost in combat. The game names you as the cause."
        );
        // Another ship's end is no death of the player.
        assert!(read(&[WRECK]).deaths.is_empty());
        // Without the line on the ship there is no cause to name.
        assert_eq!(
            read(&[DEAD]).deaths[0].tell("X").1,
            "The game gives no reason."
        );
    }
    #[test]
    fn other_deaths() {
        let s = read(&[MINE, HURT, BODY]);
        assert_eq!(s.deaths[0].cause, Cause::Down);
        assert_eq!(s.deaths[0].at, stamped(HURT).unwrap());
        // Revived: no body, no death.
        assert!(read(&[HURT]).deaths.is_empty());
        let s = read(&[MINE, BODY]);
        assert_eq!(
            (s.deaths[0].cause, s.deaths[0].at),
            (Cause::Unknown, stamped(BODY).unwrap() - RETURN)
        );
        let air = "<2026-12-23T06:55:59.000Z> [Notice] <[STAMINA] Player started suffocating> Player[Sample] Details:";
        assert_eq!(read(&[MINE, air, BODY]).deaths[0].cause, Cause::Air);
        let fine = air.replace("started", "stopped");
        assert_eq!(read(&[MINE, air, &fine, BODY]).deaths[0].cause, Cause::Unknown);
        assert_eq!(
            who("PU_Pilots-Human-ShatteredBlade-Pilot_Light"),
            "Human Shattered Blade Pilot (NPC)"
        );
        assert_eq!(who("DRAK_Cutlass_Black"), "DRAK Cutlass Black");
        let player = if cfg!(feature = "owner") { "Some-Player" } else { "another player" };
        assert_eq!(who("Some-Player"), player);
    }
    #[test]
    fn the_body_of_another_player() {
        let other = BODY.replace("900000000001", "900000000002");
        assert!(read(&[MINE, &other, &other]).deaths.is_empty());
        // Being down oneself makes another body no more one's own, and the
        // death that follows keeps its cause and its time.
        let s = read(&[MINE, HURT, &other, BODY]);
        assert_eq!((s.deaths.len(), s.deaths[0].cause, s.deaths[0].at), (1, Cause::Down, stamped(HURT).unwrap()));
        // The other things on a body do not say whose it is.
        let thing = BODY.replace("Body_ItemPort", "Armor_Legs");
        assert!(read(&[MINE, &thing]).deaths.is_empty());
        // The stand-in of a login gives way to the real body.
        let stand_in = MINE.replace("900000000001", "200000000218");
        assert_eq!(read(&[&stand_in, MINE, BODY]).deaths.len(), 1);
        // Another player's attachment is not the player's body.
        let theirs = MINE.replace("Sample", "Other").replace("900000000001", "900000000002");
        assert_eq!(read(&[MINE, &theirs, BODY]).deaths.len(), 1);
        assert!(read(&[MINE, &theirs, &other]).deaths.is_empty());
        // Without the player's own body, only a fall before it makes a death.
        assert!(read(&[BODY]).deaths.is_empty());
        assert_eq!(read(&[HURT, BODY]).deaths[0].cause, Cause::Down);
    }
    #[test]
    fn the_deaths_of_others_leave_the_list_and_can_return() {
        let i = incidents();
        let body = |at: &str, id: &str| BODY.replace("2026-12-23T06:56:47.824Z", at).replace("900000000001", id);
        let (mine, other) = ("900000000001", "900000000002");
        // Without a fall before it, each of these was saved with no cause.
        let rows = [
            body("2026-12-23T07:10:00.000Z", other),
            body("2026-12-23T08:10:00.000Z", mine),
            // Both at once: the player's own death stays.
            body("2026-12-23T09:10:00.000Z", other),
            body("2026-12-23T09:10:03.000Z", mine),
            // From a log that is gone, so nothing says whose it was.
            body("2026-12-23T10:10:00.000Z", other),
        ];
        let saved = |row: &str| Death {
            at: stamped(row).unwrap() - RETURN, cause: Cause::Unknown, class: String::new(), reason: String::new(),
            killer: String::new(), own: false, place: String::new(), exact: None, last: None,
        };
        let mut before: Vec<_> = [0, 1, 2, 4].map(|n| saved(&rows[n])).into();
        // The telemetry saw this one, whatever the log says at that moment.
        let seen = body("2026-12-23T11:10:00.000Z", other);
        before.push(Death { exact: Some(stamped(&seen).unwrap() - RETURN), ..saved(&seen) });
        // A fall and another's body after it, in a log that is there. And one
        // from a log that is gone, which stays.
        let fell = |row: &str| Death { cause: Cause::Down, ..saved(row) };
        before.push(fell(&body("2026-12-23T08:40:00.000Z", other)));
        before.push(fell(&body("2026-12-23T14:10:00.000Z", other)));
        before.sort_by_key(|d| d.at);
        i.inner.lock().unwrap().book.deaths = before.clone();
        let kept: Vec<_> = [1, 3, 5, 6].map(|n| before[n].clone()).into();
        let dir = std::env::temp_dir().join(format!("dogleg-bodies-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let current = dir.join("Game.log");
        fs::write(dir.join("Game Build(1).log"), [MINE, &rows[0], &rows[1], &rows[2], ""].join("\n")).unwrap();
        fs::write(&current, [MINE, &rows[2], &rows[3], &seen, ""].join("\n")).unwrap();
        // No folder of old logs: nothing is touched, and it is tried again.
        i.clean(&dir.join("none"), &current);
        assert!(!i.inner.lock().unwrap().book.cleaned);
        i.clean(&dir, &current);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(i.inner.lock().unwrap().book.deaths, kept);
        // Saved and read again, they can still return, and then stay.
        let text = serde_json::to_vec(&i.inner.lock().unwrap().book).unwrap();
        i.inner.lock().unwrap().book = serde_json::from_slice(&text).unwrap();
        assert_eq!(i.put_back(), 3);
        i.clean(&dir, &current);
        assert_eq!(i.inner.lock().unwrap().book.deaths, before);
    }
    fn incidents() -> Incidents {
        Incidents {
            gear: Default::default(),
            parts: Default::default(),
            path: None,
            inner: Default::default(),
            memory: Default::default(),
        }
    }
    #[test]
    fn pops_up_once() {
        let i = incidents();
        let name = |c: &str| c.to_owned();
        let at = stamped(BODY).unwrap();
        for s in 0..40 {
            // The air runs out while the player still lives.
            let air = if s < 10 { 0.5 } else { 0. };
            i.observe(
                &json!({"movement":"EVA","location":"Nyx","oxygen":air,"vitalHealth":0.4}),
                at - RETURN - 40_000 + s * 1000,
            );
        }
        let s = read(&[MINE, BODY]);
        i.take(&s.deaths, &[], Some(at + 1000), &name);
        i.take(&s.deaths, &[], Some(at + 2000), &name);
        let mut frame = json!({});
        i.attach(&mut frame, false);
        assert_eq!(frame["death"]["title"], "You suffocated");
        assert_eq!(frame["death"]["place"], "Nyx");
        assert_eq!(i.view(&name)["deaths"].as_array().unwrap().len(), 1);
        // An old one is history, not news. A dead player's empty reading is no cause.
        let i = incidents();
        i.take(&s.deaths, &[], Some(at + 3_600_000), &name);
        i.attach(&mut json!({}), true);
        assert!(i.inner.lock().unwrap().popup.is_none());
        let i = incidents();
        for s in 0..40 {
            i.observe(
                &json!({"oxygen":0.0,"vitalHealth":0.0}),
                at - RETURN - 40_000 + s * 1000,
            );
        }
        i.take(&s.deaths, &[], Some(at), &name);
        assert_eq!(i.inner.lock().unwrap().book.deaths[0].cause, Cause::Unknown);
    }
    #[test]
    fn how_a_run_ended() {
        let first = "<2026-12-23T05:25:25.000Z> Log started";
        let end = "<2026-12-23T06:34:32.634Z> [CIG] CCIGBroker::FastShutdown";
        let mut s = Scan::default();
        s.observe(first);
        assert_eq!(s.verdict().unwrap().end, End::Cut);
        s.observe(end);
        assert!(s.verdict().is_none());
        let mut s = Scan::default();
        for row in [
            first,
            "Process Memory Status: 28072MB working set size, 40027MB commit size (41903MB peak), 137775MB left to commit",
            "System Memory Status: 65457MB total physical, 19032MB free physical, 196529MB system wide commit limit",
            "Cloud Imperium Games public crash handler taking over...",
            "Exception EXCEPTION_ACCESS_VIOLATION(0xC0000005) addr=0x0 digest=0",
            "Is fatal error: No",
            "Is out of system memory: No",
        ] {
            s.observe(row);
        }
        let c = s.verdict().unwrap();
        assert_eq!(
            (c.end, c.game, c.free),
            (End::Crash, Some(28_072), Some(19_032))
        );
        assert_eq!(c.error, "EXCEPTION_ACCESS_VIOLATION");
        s.observe("Is GPU crash: Yes");
        s.observe("Is out of video memory: Yes");
        assert_eq!(s.verdict().unwrap().end, End::Video);
        // The player's last moments go with it, once.
        let i = incidents();
        let c = s.verdict().unwrap();
        i.observe(&json!({"ship":"Prospector","location":"Nyx","jumpState":4,"dest":"Levski","underFire":true}), c.at + 2000);
        i.crash(c.clone());
        i.crash(c);
        let v = i.view(&|c| c.to_owned());
        assert_eq!(v["crashes"].as_array().unwrap().len(), 1);
        assert_eq!(
            v["crashes"][0]["scene"]["doing"],
            "In quantum travel to Levski, under fire"
        );
    }
    #[test]
    fn rentals() {
        let ask = "<2026-12-20T01:42:22.769Z> [Notice] <CEntityComponentShoppingProvider::SendRentalRequest> Sending SShopRentalRequest - playerId[2] shopId[1] shopName[SCShop_Levski_ShipRentals_Teachs] kioskId[1] client_price[1750000.000000] itemClassGUID[528fdddc] itemName[ESPR_Prowler_Utility] offering[2] currencyType[UEC] [Team_CoreGameplayFeatures][Shops][UI]";
        let yes = "<2026-12-20T01:42:23.319Z> [Notice] <CEntityComponentShoppingProvider::RmShopFlowResponse> Shop Flow Response - playerId[2] result[Success] [Team_CoreGameplayFeatures][Shops][UI]";
        let s = read(&[ask, yes]);
        assert_eq!((s.rentals[0].days, s.rentals[0].price), (7, 1750000));
        assert_eq!(s.rentals[0].shop, "Levski ShipRentals Teachs");
        assert!(read(&[ask]).rentals.is_empty());
        assert!(
            read(&[ask, &yes.replace("Success", "Failed")])
                .rentals
                .is_empty()
        );
        assert!(
            read(&[&ask.replace("1750000.000000", "0.000000"), yes])
                .rentals
                .is_empty()
        );
    }
    #[test]
    #[ignore = "Reads this PC's own game logs. Run from the project root"]
    fn local_logs() {
        let i = incidents();
        let name = |c: &str| c.to_owned();
        let begun = Instant::now();
        i.backups(&game::old_logs(), &name);
        eprintln!("old logs in {:?}", begun.elapsed());
        let mut tail = Tail::default();
        tail.follow(&game::log()).unwrap();
        i.take(&tail.scan.deaths, &tail.scan.rentals, None, &name);
        eprintln!("current log ended with {:?}", tail.scan.verdict());
        let v = i.view(&name);
        for d in v["deaths"].as_array().unwrap() {
            eprintln!("{} {} | {}", d["id"], d["title"], d["detail"]);
        }
        for c in v["crashes"].as_array().unwrap() {
            eprintln!("{c}");
        }
        eprintln!("{:?}", i.rentals());
    }
}
