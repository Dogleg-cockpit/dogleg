//! Jumps that were cut short, ships lost and ships shot down, from the game's
//! logs. Another player is never named here: the logs do, but this page only
//! says that it was one. Reads the logs, and writes nothing to the game.
use crate::{App, career, control::Access, drivers, game, earnings, fitted, incidents, inventory, jobs, range, runs};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

/// Raised when the old logs hold something new to read.
const READING: u32 = 2;
/// Old logs read in one go, so the newest are counted soon.
const BATCH: usize = 12;
const CHUNK: u64 = 4 * 1024 * 1024;
/// The game says the same end of a jump more than once within seconds.
const AGAIN: i64 = 10_000;
/// A collision this long before a death is what ended the ship. In the logs of
/// 2026 it came 0.1 to 1 second before, or many minutes.
const HIT: i64 = 5_000;
/// How fresh a line must be for the telemetry of now to belong to it.
const FRESH: i64 = 30_000;
/// Places kept from the telemetry.
const PLACES: usize = 4000;
const MINE: [&[u8]; 8] = [
    b" [Notice] <CMapDisplayStarMap::CancelQuantumRoute>",
    b" [Notice] <Incinerate request sent>",
    b" [Notice] <Vehicle Destroyed>",
    b" [Notice] <FatalCollision>",
    b" [Notice] <Vehicle Control Flow>",
    b" [Notice] <QT Abort Reason Engage Toggle>",
    b" [Notice] <AccountLoginCharacterStatus_Character>",
    b" [Notice] <Calculate Route>",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "lowercase")]
enum Ev {
    /// A jump ended early. `jam`: the game says an interdiction jammer did it.
    Stop { at: i64, hull: String, jam: bool, flown: f64, whole: f64 },
    /// The class behind a hull's number.
    Hull { at: i64, hull: String, class: String },
    /// The player let go of a ship's controls.
    Helm { at: i64, class: String },
    /// A route was plotted. The log names where it starts.
    From { at: i64, place: String },
    /// The player shot a ship down.
    Kill { at: i64, class: String, player: bool },
    /// The player's own ship was destroyed. `by` is empty, `you`, `player`, or
    /// what the game calls a computer opponent.
    Lost { at: i64, hull: String, class: String, reason: String, by: String },
    /// A ship was removed at a ship terminal, which the game calls incinerated.
    Burnt { at: i64, hull: String },
    /// The player's ship hit something.
    Hit { at: i64, hull: String },
    /// The player died in a ship that was destroyed.
    Dead { at: i64, hull: String, class: String },
    Took { at: i64, id: String, title: String },
    Closed { at: i64, id: String },
    /// Left the server.
    Off { at: i64 },
}
impl Ev {
    fn at(&self) -> i64 {
        match self {
            Ev::Stop { at, .. }
            | Ev::Hull { at, .. }
            | Ev::Helm { at, .. }
            | Ev::From { at, .. }
            | Ev::Kill { at, .. }
            | Ev::Lost { at, .. }
            | Ev::Hit { at, .. }
            | Ev::Burnt { at, .. }
            | Ev::Dead { at, .. }
            | Ev::Took { at, .. }
            | Ev::Closed { at, .. }
            | Ev::Off { at } => *at,
        }
    }
}
fn between<'a>(row: &'a str, from: &str, to: &str) -> Option<&'a str> {
    Some(row.split_once(from)?.1.split_once(to)?.0)
}
/// "DRAK_Corsair_1000000007001" as its class and number.
fn hull(name: &str) -> Option<(&str, &str)> {
    let (class, id) = name.rsplit_once('_')?;
    let ok = (9..=24).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()) && crate::ship_models::valid(class);
    ok.then_some((class, id))
}
#[derive(Default)]
struct Reader {
    runs: runs::Reader,
    /// How many of the lines above are already counted here.
    read: usize,
    events: Vec<Ev>,
    /// The player's own number. It is not kept.
    me: String,
    hulls: HashSet<String>,
    gone: HashSet<String>,
    from: String,
    stop: (String, i64),
    /// The route plotted now and the fuel it takes. It is not kept.
    plan: Option<range::Plan>,
}
impl Reader {
    fn wants(&self, row: &[u8]) -> bool {
        self.runs.wants(row) || row.get(26..).is_some_and(|r| MINE.iter().any(|kind| r.starts_with(kind)))
    }
    fn observe(&mut self, row: &str) {
        self.runs.observe(row);
        for e in &self.runs.events[self.read..] {
            match e {
                runs::Ev::Took { at, id, title, .. } => self.events.push(Ev::Took { at: *at, id: id.clone(), title: title.clone() }),
                runs::Ev::Closed { at, id, .. } => self.events.push(Ev::Closed { at: *at, id: id.clone() }),
                runs::Ev::Off { at } => self.events.push(Ev::Off { at: *at }),
                _ => {}
            }
        }
        self.read = self.runs.events.len();
        self.line(row);
    }
    fn known(&mut self, at: i64, class: &str, id: &str) {
        if self.hulls.insert(id.into()) {
            self.events.push(Ev::Hull { at, hull: id.into(), class: class.into() });
        }
    }
    fn stop(&mut self, at: i64, hull: &str, jam: bool, flown: f64, whole: f64) {
        if self.stop.0 == hull && at - self.stop.1 < AGAIN {
            return;
        }
        self.stop = (hull.into(), at);
        self.events.push(Ev::Stop { at, hull: hull.into(), jam, flown, whole });
    }
    fn line(&mut self, row: &str) -> Option<()> {
        let (at, rest) = (runs::stamp(row)?, row.get(26..)?.strip_prefix(" [Notice] <")?);
        if rest.starts_with("AccountLoginCharacterStatus_Character>") {
            self.me = between(rest, " geid ", " ")?.into();
        } else if rest.starts_with("Vehicle Control Flow>") {
            if rest.contains("ClearDriver: Local client node [") {
                let (class, id) = hull(between(rest, "control token for '", "'")?)?;
                self.known(at, class, id);
                self.events.push(Ev::Helm { at, class: class.into() });
            }
        } else if rest.starts_with("Calculate Route>") {
            if let Some(name) = rest.split_once("|CSCItemNavigation").and_then(|(head, _)| head.rsplit('|').next()?.trim().split_once('['))
                && let Some((class, id)) = hull(name.0)
                && career::aboard(row).is_some()
            {
                self.known(at, class, id);
            }
            // Until autumn 2026 the log used another unit, with small numbers.
            if let Some(fuel) = between(rest, " fuel estimate ", " ").and_then(|n| n.parse::<f64>().ok()).filter(|n| (1000. ..1e9).contains(n))
                && let Some(class) = career::aboard(row)
            {
                self.plan = Some(range::Plan { at, class, fuel });
            }
            let place = between(rest, "Projected Start Location is ", " for route to destination")?.trim();
            if place != self.from && !place.is_empty() && place.len() <= 96 && !place.chars().any(char::is_control) {
                self.from = place.into();
                self.events.push(Ev::From { at, place: place.into() });
            }
        } else if rest.starts_with("QT Replica Abort In Flight>") {
            if between(rest, "LastExitReason: ", " ArrivalFailureFlags")?.contains("Interdiction") {
                let secs = |key| between(rest, key, " ").and_then(|s| s.parse::<f64>().ok()).filter(|s| (0. ..1e6).contains(s)).unwrap_or(0.);
                let (now, total) = (secs("ElapsedSeconds: "), secs("TotalSeconds: "));
                let id = between(rest, "Vehicle: ", " ")?;
                // The game gives this reason too when the player calls the jump
                // off: all 25 in December 2026 came in the same millisecond as
                // the player's own toggle. Without one it was a jammer.
                if let Some(Ev::Stop { at: was, hull, jam: false, flown, whole }) = self.events.last_mut()
                    && hull == id
                    && at - *was < 1000
                {
                    (*flown, *whole) = (now, total);
                } else {
                    self.stop(at, id, true, now, total);
                }
            }
        } else if rest.starts_with("QT Abort Reason Engage Toggle>") {
            self.stop(at, between(rest, "Vehicle: ", " ")?, false, 0., 0.);
        } else if rest.starts_with("CMapDisplayStarMap::CancelQuantumRoute>") || rest.starts_with("Quantum Drive Arrived") {
            self.plan = None;
        } else if rest.starts_with("Incinerate request sent>") {
            let id = between(rest, "for vehicle [", "]").filter(|id| id.parse::<u64>().is_ok())?;
            self.events.push(Ev::Burnt { at, hull: id.into() });
        } else if rest.starts_with("FatalCollision>") {
            // Other players' crashes nearby are in the log too.
            if rest.contains("PlayerPilot: 1]") {
                let (_, id) = hull(between(rest, "for vehicle ", " ")?)?;
                self.events.push(Ev::Hit { at, hull: id.into() });
            }
        } else if rest.starts_with("Vehicle Destroyed>") {
            self.wreck(at, rest);
        } else if rest.starts_with("[ActorState] Dead>") {
            let (class, id) = hull(between(rest, " from zone '", "'")?)?;
            // Dying in a wreck, or in somebody else's ship, is no loss of a ship.
            let others = self.gone.contains(id) && !self.events.iter().any(|e| matches!(e, Ev::Lost { hull, .. } if hull == id));
            if others || ["_Unmanned", "_Boarded", "_PU_", "_AI_"].iter().any(|k| class.contains(k)) {
                return None;
            }
            self.events.push(Ev::Dead { at, hull: id.into(), class: class.into() });
        }
        Some(())
    }
    fn wreck(&mut self, at: i64, rest: &str) -> Option<()> {
        let id = between(rest, "' [", "]")?;
        let class = between(rest, " class '", "'").filter(|c| crate::ship_models::valid(c))?;
        let reason = between(rest, "destroyed: reason [", "]")?;
        let owner = between(rest, "(owner player [", "]")?;
        let (killer, by) = between(rest, " killer '", "]")?.rsplit_once("' [")?;
        let mine = !self.me.is_empty() && by == self.me;
        // A ship can be damaged beyond use first and then break up.
        if self.me.is_empty() || id.len() > 24 || !self.gone.insert(id.into()) || !(owner == self.me || mine) {
            return None;
        }
        if owner == self.me {
            let by = if mine {
                "you"
            } else if by == "0" || by == id || killer == "none" {
                ""
            } else if killer.starts_with("PU_") || killer.starts_with("AIModule") || hull(killer).is_some() {
                incidents::bare(killer)
            } else {
                "player"
            };
            let short: String = reason.chars().take(40).collect();
            self.events.push(Ev::Lost { at, hull: id.into(), class: class.into(), reason: short, by: by.chars().take(96).collect() });
        } else if reason == "Combat" && !class.contains("_Command_Module") {
            // A Caterpillar's bridge breaks off as a wreck of its own.
            self.events.push(Ev::Kill { at, class: class.into(), player: owner != "0" });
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
        if reader.wants(&row) {
            reader.observe(String::from_utf8_lossy(&row).trim_end());
        }
    }
}

/// What a computer opponent's class says: its ship and its side.
fn side(class: &str) -> (&str, &'static str) {
    let cut = ["_PU_AI", "_AI_Super", "_AI_", "_PU_", "_Boarded"].iter().filter_map(|k| class.find(k)).min();
    let (ship, tail) = class.split_at(cut.unwrap_or(class.len()));
    let tail = tail.to_ascii_lowercase();
    let who = if tail.contains("van") || class.starts_with("VNCL_") {
        "Vanduul"
    } else if tail.contains("crim") || tail.contains("board") {
        "Criminal"
    } else {
        "NPC"
    };
    (ship, who)
}
#[derive(Debug, Default, PartialEq)]
struct Story {
    stops: Vec<Stop>,
    lost: Vec<Lost>,
    kills: Vec<Kill>,
}
#[derive(Debug, PartialEq)]
struct Stop {
    at: i64,
    class: String,
    jam: bool,
    flown: f64,
    whole: f64,
    from: String,
}
#[derive(Debug, PartialEq)]
struct Lost {
    at: i64,
    class: String,
    reason: String,
    by: String,
    died: bool,
    /// Only a collision or the death itself tells of it.
    guess: bool,
}
#[derive(Debug, PartialEq)]
struct Kill {
    at: i64,
    class: String,
    player: bool,
    /// What the player flew, by the controls let go next.
    with: String,
    missions: Vec<String>,
}
/// One log's lines put together. Nothing carries over from one log to the next.
fn fold(events: &[Ev], story: &mut Story) {
    let mut hulls: HashMap<&str, &str> = HashMap::new();
    for e in events {
        if let Ev::Hull { hull, class, .. } | Ev::Lost { hull, class, .. } | Ev::Dead { hull, class, .. } = e {
            hulls.insert(hull, class);
        }
    }
    let mut open: Vec<(&str, &str)> = vec![];
    let mut from = "";
    let mut lost: HashMap<&str, usize> = HashMap::new();
    let mut hits: HashMap<&str, i64> = HashMap::new();
    for (i, e) in events.iter().enumerate() {
        match e {
            Ev::From { place, .. } => from = place,
            Ev::Took { id, title, .. } if !open.iter().any(|o| o.0 == id) => open.push((id, title)),
            Ev::Closed { id, .. } => open.retain(|o| o.0 != id),
            Ev::Off { .. } => {
                open.clear();
                from = "";
            }
            Ev::Hit { at, hull } => drop(hits.insert(hull, *at)),
            Ev::Stop { at, hull, jam, flown, whole } => story.stops.push(Stop {
                at: *at,
                class: hulls.get(hull.as_str()).copied().unwrap_or_default().into(),
                jam: *jam,
                flown: *flown,
                whole: *whole,
                from: from.into(),
            }),
            Ev::Lost { at, hull, class, reason, by } => {
                lost.insert(hull, story.lost.len());
                let (at, class, reason, by) = (*at, class.clone(), reason.clone(), by.clone());
                story.lost.push(Lost { at, class, reason, by, died: false, guess: false });
            }
            Ev::Dead { at, hull, class } => {
                if let Some(n) = lost.get(hull.as_str()) {
                    story.lost[*n].died = true;
                    continue;
                }
                // Before November the log had no line for a destroyed ship.
                let hit = hits.get(hull.as_str()).is_some_and(|h| at - h < HIT);
                lost.insert(hull, story.lost.len());
                let reason = if hit { "Collision" } else { "" };
                story.lost.push(Lost { at: *at, class: class.clone(), reason: reason.into(), by: String::new(), died: true, guess: true });
            }
            Ev::Kill { at, class, player } => {
                let next = events[i..].iter().take_while(|e| !matches!(e, Ev::Off { .. }));
                let with = next.filter_map(|e| if let Ev::Helm { class, .. } | Ev::Dead { class, .. } = e { Some(class) } else { None }).next();
                story.kills.push(Kill {
                    at: *at,
                    class: class.clone(),
                    player: *player,
                    with: with.cloned().unwrap_or_default(),
                    missions: open.iter().map(|o| o.1.to_owned()).collect(),
                });
            }
            _ => {}
        }
    }
}

/// The log of the running game, read as it grows.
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
            for row in buf[..last].split(|c| *c == b'\n') {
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
#[serde(default)]
struct Saved {
    reading: u32,
    /// The lines of each finished log, by its file name.
    logs: BTreeMap<String, Vec<Ev>>,
    /// Where the player was when a line came, and where a jump led to, from
    /// the telemetry. The logs have neither, so this cannot be read again.
    places: BTreeMap<i64, (String, String)>,
}
#[derive(Default)]
struct Inner {
    saved: Saved,
    live: Tail,
    /// How many of the live log's lines have been given a place.
    placed: usize,
    left: usize,
    /// The last place and destination the telemetry gave, and when.
    seen: (i64, String, String),
}
pub struct Fights {
    /// Without one, as in the simulator, nothing is kept.
    path: Option<String>,
    inner: Mutex<Inner>,
}
impl Fights {
    pub fn open(mock: bool) -> Self {
        if mock {
            let saved = Saved { reading: READING, logs: BTreeMap::from([("sample".into(), sample(earnings::now()))]), ..Default::default() };
            return Self { path: None, inner: Mutex::new(Inner { saved, ..Default::default() }) };
        }
        let path = ".local/fights-live.json";
        let mut saved: Saved = crate::store::get(path);
        if saved.reading != READING {
            saved.logs.clear();
        }
        Self { path: Some(path.into()), inner: Mutex::new(Inner { saved, ..Default::default() }) }
    }
    /// One frame of play.
    pub fn observe(&self, d: &Value, at: i64) {
        let mut inner = self.inner.lock().unwrap();
        let text = |k: &str| d[k].as_str().unwrap_or_default().to_owned();
        // The destination goes away as the jump ends, so the last one stays a moment.
        let to = text("dest");
        let to = if to.is_empty() && at - inner.seen.0 < FRESH { std::mem::take(&mut inner.seen.2) } else { to };
        let since = if to.is_empty() || d["dest"].is_string() { at } else { inner.seen.0 };
        inner.seen = (since, text("location"), to);
    }
    fn live(&self, log: &Path) {
        let mut guard = self.inner.lock().unwrap();
        let inner = &mut *guard;
        let tag = inner.live.tag.clone();
        if let Err(e) = inner.live.follow(log)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error=%e, "Fights: the game log could not be read");
        }
        if inner.live.tag != tag {
            inner.placed = 0;
        }
        let now = earnings::now();
        let fresh = &inner.live.reader.events[inner.placed.min(inner.live.reader.events.len())..];
        let mut new = false;
        for e in fresh {
            if matches!(e, Ev::Stop { .. } | Ev::Kill { .. } | Ev::Lost { .. })
                && (now - e.at()).abs() < FRESH
                && (now - inner.seen.0).abs() < FRESH
                && !(inner.seen.1.is_empty() && inner.seen.2.is_empty())
            {
                let to = if matches!(e, Ev::Stop { .. }) { inner.seen.2.clone() } else { String::new() };
                inner.saved.places.insert(e.at(), (inner.seen.1.clone(), to));
                new = true;
            }
        }
        inner.placed = inner.live.reader.events.len();
        if new {
            while inner.saved.places.len() > PLACES {
                inner.saved.places.pop_first();
            }
            self.save(inner);
        }
    }
    fn save(&self, inner: &mut Inner) {
        inner.saved.reading = READING;
        if let Some(path) = &self.path
            && let Ok(text) = serde_json::to_vec(&inner.saved)
            && let Err(e) = crate::store::put(path, text)
        {
            tracing::warn!(error=%e, "Fights not saved");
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
        let mut done = vec![];
        for (_, name) in new.into_iter().take(BATCH) {
            match read(&dir.join(&name)) {
                Ok(events) => done.push((name, events)),
                Err(e) => tracing::warn!(error=%e, "Fights: an old log could not be read"),
            }
        }
        let mut inner = self.inner.lock().unwrap();
        inner.left = total.saturating_sub(done.len());
        if !done.is_empty() {
            inner.saved.logs.extend(done);
            self.save(&mut inner);
        }
    }
    /// Hulls of the player's that were destroyed or removed.
    fn gone(&self) -> Vec<(i64, u64, String, &'static str)> {
        let inner = self.inner.lock().unwrap();
        let logs = inner.saved.logs.values().flatten().chain(&inner.live.reader.events);
        let one = |e: &Ev| match e {
            Ev::Lost { at, hull, class, .. } => Some((*at, hull.parse().ok()?, class.clone(), "was destroyed")),
            Ev::Burnt { at, hull } => Some((*at, hull.parse().ok()?, String::new(), "was removed at a ship terminal")),
            _ => None,
        };
        logs.filter_map(one).collect()
    }
    fn view(&self, name: &dyn Fn(&str) -> String) -> Value {
        let inner = self.inner.lock().unwrap();
        let mut story = Story::default();
        for log in inner.saved.logs.values() {
            fold(log, &mut story);
        }
        fold(&inner.live.reader.events, &mut story);
        let place = |at: i64| inner.saved.places.get(&at).cloned().unwrap_or_default();
        let mut seen = HashSet::new();
        let mut stops: Vec<Value> = vec![];
        for s in story.stops.iter().filter(|s| seen.insert((s.at, 0))) {
            let (near, to) = place(s.at);
            let part = (s.whole > 0.).then(|| (s.flown / s.whole).clamp(0., 1.));
            stops.push(json!({"at":s.at,"ship":ship(&s.class, name),"jam":s.jam,"flown":s.flown,"whole":s.whole,"part":part,
                "from":s.from,"near":near,"to":to}));
        }
        let mut lost: Vec<Value> = vec![];
        for l in story.lost.iter().filter(|l| seen.insert((l.at, 1))) {
            let by = match l.by.as_str() {
                "" | "you" => None,
                "player" => Some("another player".to_owned()),
                other => Some(incidents::who(other)),
            };
            let why = if !l.guess {
                incidents::why(&l.reason, by.as_deref(), l.by == "you")
            } else if l.reason.is_empty() {
                "The game recorded no cause.".into()
            } else {
                "Probably a collision, noted just before you died.".into()
            };
            lost.push(json!({"at":l.at,"ship":ship(&l.class, name),"why":why,"died":l.died,"guess":l.guess,"near":place(l.at).0}));
        }
        let mut kills: Vec<Value> = vec![];
        for k in story.kills.iter().filter(|k| seen.insert((k.at, 2))) {
            let (class, who) = side(&k.class);
            // With several contracts open the log does not say which it was for.
            let mission = if k.missions.len() == 1 { k.missions[0].as_str() } else { "" };
            kills.push(json!({"at":k.at,"ship":ship(class, name),"side":if k.player { "Player" } else { who },
                "with":ship(&k.with, name),"mission":mission,"open":k.missions.len(),"near":place(k.at).0}));
        }
        for list in [&mut stops, &mut lost, &mut kills] {
            list.sort_by_key(|r| std::cmp::Reverse(r["at"].as_i64()));
        }
        json!({"stops":stops,"lost":lost,"kills":kills,"left":inner.left})
    }
}
fn ship(class: &str, name: &dyn Fn(&str) -> String) -> String {
    if class.is_empty() { String::new() } else { name(class) }
}
pub async fn get(State(app): State<Arc<App>>, Extension(access): Extension<Access>) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let state = app.clone();
    tokio::task::spawn_blocking(move || state.fights.view(&|class| incidents::ship(&state, class)))
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
/// Tell the inventory which ships are no more, and the earnings which ship each
/// insurance claim was for.
fn tell(app: &App) {
    let claims = app.fitted.claims();
    app.inventory.lost(no_more(&app.fights, &claims, &|class| incidents::ship(app, class)));
    // Only a claim whose new hull the log named is sure of its ship.
    let named = claims.iter().filter(|c| c.hull.is_some()).filter_map(|c| {
        let class = c.class.clone()?;
        let ship = incidents::ship(app, &class);
        Some((c.at, jobs::Craft { class, ship }))
    });
    app.feed.earnings.name_claims(&named.collect::<Vec<_>>());
}
fn no_more(fights: &Fights, claims: &[fitted::Claimed], name: &dyn Fn(&str) -> String) -> Vec<inventory::Gone> {
    let mut gone: Vec<inventory::Gone> = vec![];
    for (at, hull, class, why) in fights.gone() {
        let ship = ship(&class, name);
        gone.push(inventory::Gone { at, hull: Some(hull), ship, why, sure: true });
    }
    for c in claims {
        let ship = c.class.as_deref().map(name).unwrap_or_default();
        let hull = c.before.as_deref().and_then(|h| h.parse().ok());
        // A claim with no known hull can still be of that kind of ship.
        if hull.is_some() || !ship.is_empty() {
            gone.push(inventory::Gone { at: c.at, hull, ship, why: "was claimed on insurance", sure: c.sure });
        }
    }
    gone.sort_by_key(|g| g.at);
    gone
}
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    crate::keep::task("fight watch", app.clone(), |state| async move {
        let mut frames = state.feed.display.subscribe();
        while frames.changed().await.is_ok() {
            let data = frames.borrow_and_update()["data"].clone();
            if data.is_object() {
                state.fights.observe(&data, earnings::now());
            }
        }
    });
    tokio::spawn(async move {
        // The other pages read the same folder first. This waits its turn.
        tokio::time::sleep(Duration::from_secs(50)).await;
        for turn in 0u32.. {
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let log = &game::log();
                state.fights.live(log);
                state.feed.range.plot(state.fights.inner.lock().unwrap().live.reader.plan.clone());
                if turn == 0 || state.fights.inner.lock().unwrap().left > 0 || turn.is_multiple_of(12) {
                    state.fights.backups(&log.with_file_name("logbackups"));
                }
                if turn.is_multiple_of(3) {
                    tell(&state);
                }
            })
            .await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}
/// What the simulator shows. All of it is made up.
fn sample(now: i64) -> Vec<Ev> {
    const HOUR: i64 = 3_600_000;
    let t = |h: i64| now - h * HOUR;
    let kill = |at, class: &str| Ev::Kill { at, class: class.into(), player: false };
    let mut list = vec![
        Ev::Hull { at: t(60), hull: "1000000000001".into(), class: "DRAK_Corsair".into() },
        Ev::From { at: t(60), place: "Levski".into() },
        Ev::Stop { at: t(59), hull: "1000000000001".into(), jam: true, flown: 49., whole: 205. },
        Ev::Took { at: t(58), id: "a".into(), title: "Remove Hostile Forces".into() },
        kill(t(57), "AEGS_Gladius_PU_AI_CRIM_IK"),
        kill(t(57) + 90_000, "VNCL_Glaive_PU_AI_VAN"),
        Ev::Helm { at: t(56), class: "DRAK_Corsair".into() },
        Ev::Closed { at: t(56), id: "a".into() },
        Ev::Stop { at: t(30), hull: "1000000000001".into(), jam: false, flown: 12., whole: 80. },
        Ev::Lost {
            at: t(29),
            hull: "1000000000001".into(),
            class: "DRAK_Corsair".into(),
            reason: "Combat".into(),
            by: "PU_Pilots-Vanduul-Pilot_Light".into(),
        },
        Ev::Hit { at: t(5), hull: "1000000000002".into() },
        Ev::Dead { at: t(5) + 1000, hull: "1000000000002".into(), class: "MISC_Prospector".into() },
    ];
    list.sort_by_key(Ev::at);
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    const ME: &str = "<2026-12-23T06:00:00.000Z> [Notice] <AccountLoginCharacterStatus_Character> Character: createdAt 1 - geid 200000000001 - accountId 1 - name Sample - state STATE_CURRENT [Team_GameServices][Login]";
    fn wreck(at: &str, id: &str, class: &str, owner: &str, why: &str, killer: &str) -> String {
        format!("<2026-12-23T{at}.000Z> [Notice] <Vehicle Destroyed> Vehicle '{class}_{id}' [{id}] class '{class}' (owner player [{owner}], driver [0]) destroyed: reason [{why}] level [0] -> [2] flags [4066] killer {killer} authority [0] [Team_CGP4][Vehicle]")
    }
    fn story(rows: &[String]) -> Story {
        let mut r = Reader::default();
        for row in std::iter::once(&ME.to_owned()).chain(rows) {
            assert!(r.wants(row.as_bytes()), "{row}");
            r.observe(row);
        }
        assert!(!serde_json::to_string(&r.events).unwrap().contains("200000000001"), "the player's number is not kept");
        let mut s = Story::default();
        fold(&r.events, &mut s);
        s
    }
    #[test]
    fn an_interdiction_has_its_ship_and_how_far_it_got() {
        let stop = |at: &str, why: &str| format!("<2026-12-23T{at}.000Z> [Notice] <QT Replica Abort In Flight> [QuantumDrive][AbortNotice] From state: Flight_In_Progress LastExitReason: {why} ArrivalFailureFlags: 0 SpoolStatus: Complete QTStarted: 1 ElapsedSeconds: 164.210 TotalSeconds: 332.538 Powered: 1 NavTargetValid: 1 - HasAuthority: 0 Drive: 1000000007030 Vehicle: 1000000007031 [Team_CGP4][QuantumTravel]");
        let toggle = |at: &str| format!("<2026-12-23T{at}.000Z> [Notice] <QT Abort Reason Engage Toggle> [QuantumDrive][AbortNotice] Engage toggled during QT. State: Ramp_Up - HasAuthority: 0 Drive: 1 Vehicle: 1000000007031 [Team_CGP4][QuantumTravel]");
        let s = story(&[
            "<2026-12-23T15:10:00.000Z> [Notice] <Calculate Route> [ItemNavigation][CL][1] | NOT AUTH | ANVL_Hornet_F7C_Mk2_1000000007031[1000000007031]|CSCItemNavigation::CalculateRoute|Projected Start Location is Levski for route to destination 100000007032 [Team_CGP4][QuantumTravel]".into(),
            stop("15:19:49", "Interdiction Jammer Nearby"),
            stop("15:19:50", "Interdiction Jammer Nearby"),
            stop("15:23:32", "End of Journey"),
            toggle("15:40:00"),
            stop("15:40:00", "Interdiction Jammer Nearby"),
        ]);
        assert_eq!(s.stops.len(), 2);
        assert!(s.stops[0].jam && !s.stops[1].jam);
        assert_eq!((s.stops[0].class.as_str(), s.stops[0].from.as_str()), ("ANVL_Hornet_F7C_Mk2", "Levski"));
        assert_eq!((s.stops[0].flown, s.stops[0].whole), (164.21, 332.538));
        assert_eq!((s.stops[1].flown, s.stops[1].whole), (164.21, 332.538), "called off by the player, whatever reason the game gives");
    }
    #[test]
    fn own_ships_lost_and_ships_shot_down_are_told_apart() {
        let npc = "'PU_Pilots-Human-Criminal-Pilot_Light_100000007033' [100000007033]";
        let s = story(&[
            wreck("06:10:00", "1000000000001", "DRAK_Corsair", "200000000001", "SelfDestruct", npc),
            wreck("06:10:01", "1000000000001", "DRAK_Corsair", "200000000001", "SelfDestruct", npc),
            wreck("06:11:00", "1000000000002", "RSI_Scorpius", "200000000001", "Collision", "'Somebody Else' [200000000009]"),
            wreck("06:12:00", "1000000000003", "VNCL_Glaive_PU_AI_VAN", "0", "Combat", "'Sample' [200000000001]"),
            wreck("06:13:00", "1000000000004", "RSI_Mantis", "200000000009", "Combat", "'Sample' [200000000001]"),
            // Salvage, a bridge that breaks off, and other people's business.
            wreck("06:14:00", "1000000000005", "ORIG_890Jump_Unmanned_Salvage", "0", "GameRules", "'Sample' [200000000001]"),
            wreck("06:15:00", "1000000000006", "DRAK_Command_Module_Boarded", "0", "Combat", "'Sample' [200000000001]"),
            wreck("06:15:30", "1000000000009", "ARGO_MOTH", "200000000001", "SelfDestruct", "'ARGO_MOTH_1000000000009' [1000000000009]"),
            wreck("06:16:00", "1000000000007", "MRAI_Pulse", "200000000009", "Collision", "'none' [0]"),
            "<2026-12-23T06:20:00.000Z> [Notice] <Vehicle Control Flow> CVehicleMovementBase::ClearDriver: Local client node [200000000001] releasing control token for 'ANVL_Arrow_1000000000008' [1000000000008] [Team_CGP4][Vehicle]".into(),
        ]);
        let lost: Vec<_> = s.lost.iter().map(|l| (l.class.as_str(), l.by.as_str(), l.died)).collect();
        assert_eq!(lost, [("DRAK_Corsair", "PU_Pilots-Human-Criminal-Pilot_Light", false), ("RSI_Scorpius", "player", false), ("ARGO_MOTH", "", false)]);
        let kills: Vec<_> = s.kills.iter().map(|k| (k.class.as_str(), k.player, k.with.as_str())).collect();
        assert_eq!(kills, [("VNCL_Glaive_PU_AI_VAN", false, "ANVL_Arrow"), ("RSI_Mantis", true, "ANVL_Arrow")]);
    }
    #[test]
    fn a_death_before_november_gets_its_collision() {
        let dead = |at: &str, id: &str| format!("<2026-08-01T{at}.000Z> [Notice] <[ActorState] Dead> [ACTOR STATE][CSCActorControlStateDead::PrePhysicsUpdate] Actor 'Sample' [200000000001] ejected from zone 'AEGS_Avenger_Titan_{id}' [{id}] to zone 'OOC_Stanton3_L2' [1] due to previous zone being in a destroyed vehicle with detached interior. [Team_ActorFeatures][Actor]");
        let s = story(&[
            "<2026-08-01T04:18:00.000Z> [Notice] <FatalCollision> Fatal Collision occured for vehicle AEGS_Avenger_Titan_100000007034 [Part: Nose, Pos: x: 1, y: 2, z: 3, Zone: Z, PlayerPilot: 1] after hitting entity: UNKNOWN [Zone: UNKNOWN State: ].".into(),
            dead("04:18:01", "100000007034"),
            dead("05:18:01", "100000007035"),
        ]);
        let lost: Vec<_> = s.lost.iter().map(|l| (l.reason.as_str(), l.died, l.guess)).collect();
        assert_eq!(lost, [("Collision", true, true), ("", true, true)]);
    }
    #[test]
    fn a_plotted_route_has_its_fuel() {
        let row = |t: &str, text: &str| format!("<2026-12-27T15:{t}.000Z> [Notice] <Calculate Route> [ItemNavigation][CL][1] | NOT AUTH | DRAK_Clipper_1000000007036[1000000007036]|CSCItemNavigation::CalculateRoute|{text} [Team_CGP4][QuantumTravel]");
        let mut r = Reader::default();
        r.observe(&row("39:00", "Successfully calculated route to 100000007037 fuel estimate 288817.812500"));
        assert_eq!(r.plan.as_ref().map(|p| (p.class.as_str(), p.fuel)), Some(("DRAK_Clipper", 288817.8125)));
        r.observe(&row("39:01", "Projected Start Location is Levski for route to destination 100000007037"));
        assert!(r.plan.is_some());
        let cancel = "<2026-12-27T15:40:00.000Z> [Notice] <CMapDisplayStarMap::CancelQuantumRoute> We are requesting a cancellation of the quantum route [Team_CGP5][UI]";
        assert!(r.wants(cancel.as_bytes()));
        r.observe(cancel);
        assert!(r.plan.is_none());
    }
    #[test]
    fn a_kill_belongs_to_the_only_open_contract() {
        let mut s = Story::default();
        fold(&sample(1_800_000_000_000), &mut s);
        assert_eq!(s.kills[0].missions, ["Remove Hostile Forces"]);
        assert_eq!(side("AEGS_Gladius_PU_AI_CRIM_IK"), ("AEGS_Gladius", "Criminal"));
        assert_eq!(side("VNCL_Glaive_PU_AI_VAN"), ("VNCL_Glaive", "Vanduul"));
        assert_eq!(side("RSI_Mantis"), ("RSI_Mantis", "NPC"));
    }
    #[test]
    fn a_line_as_it_comes_gets_the_place_of_the_telemetry() {
        let f = Fights::open(true);
        let now = earnings::now();
        f.observe(&json!({"location":"Nyx","dest":"Levski"}), now - 4000);
        f.observe(&json!({"location":"Nyx","dest":null}), now - 1000);
        assert_eq!(f.inner.lock().unwrap().seen.2, "Levski", "the destination outlasts the jump for a moment");
        f.observe(&json!({"location":"Nyx"}), now + 60_000);
        assert_eq!(f.inner.lock().unwrap().seen.2, "");
    }
    /// What the logs clear from a copy of the ship storages:
    /// `DOGLEG_GAME=<LIVE folder> DOGLEG_COPY=<folder with inventory-live.json>`.
    #[test]
    #[ignore]
    fn local_gone() {
        let dir = Path::new(&std::env::var("DOGLEG_GAME").unwrap()).join("logbackups");
        let copy = Path::new(&std::env::var("DOGLEG_COPY").unwrap()).to_owned();
        let me = Fights { path: None, inner: Mutex::default() };
        while { me.backups(&dir); me.inner.lock().unwrap().left > 0 } {}
        me.live(&dir.with_file_name("Game.log"));
        let load = fitted::Fitted::at(copy.join("none.json").to_str().unwrap());
        load.backups(&dir);
        load.live(&dir.with_file_name("Game.log"));
        let claims = load.claims();
        let gone = no_more(&me, &claims, &|class| class.replace('_', " "));
        println!("{} gone, {} of them sure", gone.len(), gone.iter().filter(|g| g.sure).count());
        // A hull that is no more must not turn up again.
        let inner = me.inner.lock().unwrap();
        let all: Vec<&Ev> = inner.saved.logs.values().flatten().chain(&inner.live.reader.events).collect();
        for g in gone.iter().filter(|g| g.sure) {
            let again = all.iter().filter(|e| matches!(e, Ev::Hull { at, hull, .. } | Ev::Stop { at, hull, .. } | Ev::Dead { at, hull, .. }
                if *at > g.at + 60_000 && hull.parse().ok() == g.hull));
            if again.count() > 0 {
                println!("AGAIN {g:?}");
            }
        }
        let stock = inventory::Stock::at(copy.join("inventory-live.json").to_str().unwrap());
        let kinds = |v: &Value| v["items"].as_array().map_or(0, Vec::len);
        stock.lost(gone.clone());
        let view = stock.view(&[]);
        for (list, what) in [("ships", "THERE"), ("gone", "GONE")] {
            for s in view[list].as_array().unwrap() {
                println!("{what} {} {} {} kinds, seen {} lost {} doubt {}", s["id"], s["name"], kinds(s), s["seen"], s["lost"], s["doubt"]);
            }
        }
    }
    /// This PC's own logs, as counts and ships. Names nobody.
    #[test]
    #[ignore]
    fn local_logs() {
        let dir = Path::new(&std::env::var("DOGLEG_GAME").unwrap()).join("logbackups");
        let (mut story, mut n) = (Story::default(), 0);
        for f in fs::read_dir(dir).unwrap().flatten() {
            let name = f.file_name().into_string().unwrap();
            if name.starts_with("Game Build(") && name.ends_with(".log") {
                fold(&read(&f.path()).unwrap(), &mut story);
                n += 1;
            }
        }
        let jam = story.stops.iter().filter(|s| s.jam).count();
        println!("{n} logs, {jam} interdictions, {} own stops, {} lost, {} of them guessed, {} died in, {} kills",
            story.stops.len() - jam, story.lost.len(), story.lost.iter().filter(|l| l.guess).count(),
            story.lost.iter().filter(|l| l.died).count(), story.kills.len());
        println!("no ship on {} stops, {} kills; one mission on {} kills, none on {}", story.stops.iter().filter(|s| s.class.is_empty()).count(),
            story.kills.iter().filter(|k| k.with.is_empty()).count(), story.kills.iter().filter(|k| k.missions.len() == 1).count(),
            story.kills.iter().filter(|k| k.missions.is_empty()).count());
        for l in story.lost.iter().filter(|l| !l.guess) {
            println!("{} {} {} by {}", l.at, l.class, l.reason, l.by);
        }
    }
}
