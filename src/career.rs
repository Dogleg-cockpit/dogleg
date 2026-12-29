//! The player's whole time in the game, added up from the game's own logs:
//! hours, contracts, jumps, ships and places, the days they fell on, and a
//! ribbon for each round number passed. Nothing here is typed in, nothing
//! reaches the game, and no other player's name is read.
use crate::{App, drivers, game, earnings, incidents, names, runs};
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
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

#[cfg(test)]
const SAMPLE: &str = include_str!("../examples/career/Game.log.txt");
/// Raised when the old logs hold something new to read.
const READING: u32 = 1;
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
/// A day of play runs from six in the morning to the next, so a night that
/// goes past midnight stays one day.
const DAWN: i64 = 6 * HOUR;
/// Play with a longer break than this is another session.
const BREAK: i64 = 30 * 60_000;
/// The same death is said more than once within seconds.
const AGAIN: i64 = 10_000;
/// The log in use is counted up to a few minutes ago, so a page that asks
/// again gets news only when there is some.
const STEP: i64 = 5 * 60_000;
/// Old logs read in one go, so the newest are counted soon.
const BATCH: usize = 12;
const CHUNK: u64 = 4 * 1024 * 1024;
/// The lines only this page reads, by what follows the time.
const MINE: [&[u8]; 5] = [
    b" [Notice] <Quantum Drive Arrived",
    b" [Notice] <Vehicle Control Flow>",
    b" [Notice] <[ActorState] Dead>",
    b" [Notice] <Calculate Route>",
    b" [Notice] <Claim request sent>",
];

/// What one line of a log says. Mission ids stay in the file on this PC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "lowercase")]
enum Ev {
    /// Joined a server.
    On { at: i64 },
    /// Left it, or the log ended.
    Off { at: i64 },
    Took { at: i64, id: String, title: String },
    Done { at: i64, id: String },
    Print { at: i64, name: String },
    /// A quantum jump that arrived, by the class of the ship.
    Jump { at: i64, ship: String },
    /// The player let go of a ship's controls.
    Helm { at: i64, ship: String },
    Dead { at: i64 },
    /// Where a plotted route starts, as the game names the place.
    From { at: i64, place: String },
    /// An insurance claim.
    Claim { at: i64 },
}
impl Ev {
    fn at(&self) -> i64 {
        match self {
            Ev::On { at }
            | Ev::Off { at }
            | Ev::Took { at, .. }
            | Ev::Done { at, .. }
            | Ev::Print { at, .. }
            | Ev::Jump { at, .. }
            | Ev::Helm { at, .. }
            | Ev::Dead { at }
            | Ev::From { at, .. }
            | Ev::Claim { at } => *at,
        }
    }
}
/// A ship's class from the name the log gives one ship, or nothing when the
/// text is no class.
fn class(raw: &str) -> Option<String> {
    let class = names::class(raw.trim());
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    (!class.is_empty() && class.len() <= 64 && class.chars().all(plain)).then(|| class.to_owned())
}
/// The ship a navigation line belongs to: "... | DRAK_Corsair_1021[1021]|CSCItemNavigation::".
pub(crate) fn aboard(row: &str) -> Option<String> {
    let head = row.split_once("|CSCItemNavigation")?.0;
    class(head.rsplit('|').next()?.split_once('[')?.0)
}
/// Reads one log, line by line. Contracts, blueprints and time on a server
/// are read as Mission runs reads them.
#[derive(Default)]
struct Reader {
    runs: runs::Reader,
    /// How many of the lines above are already counted here.
    read: usize,
    events: Vec<Ev>,
    done: HashSet<String>,
    place: String,
    dead: i64,
}
impl Reader {
    /// Few lines matter. The rest is looked at no further.
    fn wants(&self, row: &[u8]) -> bool {
        self.runs.wants(row) || row.get(26..).is_some_and(|r| MINE.iter().any(|kind| r.starts_with(kind)))
    }
    fn observe(&mut self, row: &str) {
        if self.runs.wants(row.as_bytes()) {
            self.runs.observe(row);
            self.take();
        }
        let (Some(at), Some(rest)) = (runs::stamp(row), row.get(26..)) else {
            return;
        };
        if rest.starts_with(" [Notice] <Quantum Drive Arrived") {
            if let Some(ship) = aboard(row) {
                self.events.push(Ev::Jump { at, ship });
            }
        } else if rest.starts_with(" [Notice] <Vehicle Control Flow>") {
            // Only the player's own hands: "Local client node [...] releasing control token for '...'".
            let ship = row
                .contains("ClearDriver: Local client node")
                .then(|| row.split_once("control token for '")?.1.split_once('\'').and_then(|s| class(s.0)))
                .flatten();
            if let Some(ship) = ship {
                self.events.push(Ev::Helm { at, ship });
            }
        } else if rest.starts_with(" [Notice] <[ActorState] Dead>") {
            if at - self.dead > AGAIN {
                self.events.push(Ev::Dead { at });
            }
            self.dead = at;
        } else if rest.starts_with(" [Notice] <Calculate Route>") {
            let place = row
                .split_once("Projected Start Location is ")
                .and_then(|(_, rest)| rest.split_once(" for route to destination"))
                .map(|(place, _)| place.trim());
            // The game plots a route many times over. Only a new place is news.
            if let Some(place) = place
                && !place.is_empty()
                && place.len() <= 64
                && !place.chars().any(char::is_control)
                && place != self.place
            {
                self.place = place.to_owned();
                self.events.push(Ev::From { at, place: place.to_owned() });
            }
        } else if row.contains(earnings::CLAIM) {
            self.events.push(Ev::Claim { at });
        }
    }
    /// Count what the contract reader found since the last look.
    fn take(&mut self) {
        for e in &self.runs.events[self.read..] {
            match e {
                runs::Ev::On { at } => self.events.push(Ev::On { at: *at }),
                runs::Ev::Off { at } => self.events.push(Ev::Off { at: *at }),
                runs::Ev::Took { at, id, title, .. } => {
                    self.events.push(Ev::Took { at: *at, id: id.clone(), title: title.clone() });
                }
                // The log says one end up to three times.
                runs::Ev::Closed { at, id, how: runs::How::Done } => {
                    if self.done.insert(id.clone()) {
                        self.events.push(Ev::Done { at: *at, id: id.clone() });
                    }
                }
                runs::Ev::Print { at, name } => self.events.push(Ev::Print { at: *at, name: name.clone() }),
                _ => {}
            }
        }
        self.read = self.runs.events.len();
    }
}
/// Everything one finished log says, with its end as a logout.
fn read(path: &Path) -> std::io::Result<Vec<Ev>> {
    let mut file = BufReader::with_capacity(1 << 20, fs::File::open(path)?);
    let (mut row, mut reader, mut last) = (vec![], Reader::default(), [0u8; 26]);
    loop {
        row.clear();
        if file.read_until(b'\n', &mut row)? == 0 {
            break;
        }
        if row.len() > 26 && row[0] == b'<' && row[25] == b'>' {
            last.copy_from_slice(&row[..26]);
        }
        if reader.wants(&row) {
            reader.observe(String::from_utf8_lossy(&row).trim_end());
        }
    }
    if reader.runs.online()
        && let Some(at) = std::str::from_utf8(&last).ok().and_then(runs::stamp)
    {
        reader.events.push(Ev::Off { at });
    }
    Ok(reader.events)
}
/// All logs put together, each list oldest first.
#[derive(Default)]
struct Folded {
    /// Stretches on a server.
    spans: Vec<(i64, i64)>,
    /// Finished contracts the player had accepted, with their titles.
    done: Vec<(i64, String)>,
    /// Each blueprint the first time it came.
    prints: Vec<(i64, String)>,
    jumps: Vec<(i64, String)>,
    helms: Vec<(i64, String)>,
    dead: Vec<i64>,
    from: Vec<(i64, String)>,
    claims: usize,
    /// How often a server was joined.
    joins: usize,
}
/// `end` closes a stretch the newest log leaves open.
fn fold(mut events: Vec<Ev>, end: Option<i64>) -> Folded {
    events.sort_by_key(Ev::at);
    let mut f = Folded::default();
    let mut titles: HashMap<String, String> = HashMap::new();
    let (mut finished, mut printed) = (HashSet::new(), HashSet::new());
    let mut on: Option<i64> = None;
    for e in events {
        match e {
            Ev::On { at } => {
                f.joins += 1;
                on.get_or_insert(at);
            }
            Ev::Off { at } => {
                if let Some(start) = on.take()
                    && at > start
                {
                    f.spans.push((start, at));
                }
            }
            Ev::Took { id, title, .. } => {
                titles.entry(id).or_insert(title);
            }
            // A contract that ends in one log can be said again in the next.
            Ev::Done { at, id } => {
                // One the player never accepted is the game's own business.
                if let Some(title) = titles.get(&id)
                    && finished.insert(id.clone())
                {
                    f.done.push((at, title.clone()));
                }
            }
            Ev::Print { at, name } => {
                if printed.insert(name.clone()) {
                    f.prints.push((at, name));
                }
            }
            Ev::Jump { at, ship } => f.jumps.push((at, ship)),
            Ev::Helm { at, ship } => f.helms.push((at, ship)),
            Ev::Dead { at } => f.dead.push(at),
            Ev::From { at, place } => f.from.push((at, place)),
            Ev::Claim { .. } => f.claims += 1,
        }
    }
    if let (Some(start), Some(end)) = (on, end)
        && end > start
    {
        f.spans.push((start, end));
    }
    f
}
/// Year, month and day of a day counted from 1970.
fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, doy - (153 * mp + 2) / 5 + 1)
}
fn date(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}
/// "1,000" for a thousand.
fn group(n: i64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
/// One kind of ribbon: its round numbers and what passing one is called.
struct Kind {
    id: &'static str,
    name: &'static str,
    steps: &'static [i64],
    say: fn(i64) -> String,
}
const KINDS: [Kind; 9] = [
    Kind { id: "hours", name: "Hours in the 'verse", steps: &[10, 50, 100, 250, 500, 1000, 2000], say: |n| format!("{} hours in the 'verse", group(n)) },
    Kind { id: "days", name: "Days played", steps: &[7, 30, 60, 100, 200, 365], say: |n| format!("{} days played", group(n)) },
    Kind { id: "streak", name: "Days in a row", steps: &[3, 7, 14, 30], say: |n| format!("{} days in a row", group(n)) },
    Kind { id: "contracts", name: "Contracts finished", steps: &[10, 50, 100, 250, 500, 1000, 2500], say: |n| format!("{} contracts finished", group(n)) },
    Kind { id: "jumps", name: "Quantum jumps", steps: &[50, 250, 500, 1000, 2500, 5000], say: |n| format!("{} quantum jumps", group(n)) },
    Kind { id: "blueprints", name: "Blueprints", steps: &[5, 25, 50, 100, 200], say: |n| format!("{} blueprints", group(n)) },
    Kind { id: "ships", name: "Ships and vehicles flown", steps: &[5, 10, 20, 30, 50, 75, 100], say: |n| format!("{} ships and vehicles flown", group(n)) },
    Kind { id: "places", name: "Places set out from", steps: &[10, 25, 50, 100], say: |n| format!("{} places set out from", group(n)) },
    Kind { id: "deaths", name: "Regenerations", steps: &[1, 10, 25, 50, 100], say: |n| if n == 1 { "First regeneration".into() } else { format!("{} regenerations", group(n)) } },
];
/// When each round number was passed, from the moment of every single one.
fn passed(times: &[i64], steps: &[i64]) -> Vec<Option<i64>> {
    steps.iter().map(|n| times.get(*n as usize - 1).copied()).collect()
}
#[derive(Default)]
struct Day {
    ms: i64,
    /// The first moment of play that day.
    first: i64,
    done: u32,
    jumps: u32,
}
#[derive(Default)]
struct Ship {
    jumps: u32,
    helm: u32,
    days: BTreeSet<i64>,
    first: i64,
    last: i64,
}
/// The ships the player had the controls of. A jump alone can be a ride in
/// someone else's, and a wreck boarded for a salvage claim is no flight.
fn helmed<'a>(f: &'a Folded, day: &dyn Fn(i64) -> i64) -> BTreeMap<&'a str, Ship> {
    let mut ships: BTreeMap<&str, Ship> = BTreeMap::new();
    let mut flown: Vec<(i64, bool, &str)> = f.jumps.iter().map(|(at, s)| (*at, true, s.as_str())).collect();
    flown.extend(f.helms.iter().map(|(at, s)| (*at, false, s.as_str())));
    flown.sort_unstable();
    for &(at, jump, class) in flown.iter().filter(|f| !f.2.ends_with("_Unmanned_Salvage")) {
        let s = ships.entry(class).or_default();
        if s.first == 0 {
            s.first = at;
        }
        s.last = s.last.max(at);
        s.days.insert(day(at));
        if jump {
            s.jumps += 1;
        } else {
            s.helm += 1;
        }
    }
    ships.retain(|_, s| s.helm > 0);
    ships
}
/// What the logs say of one ship, for the Hangar.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Flown {
    #[serde(skip)]
    pub class: String,
    pub days: usize,
    pub jumps: u32,
    pub first: i64,
    pub last: i64,
    /// Days flown in each month, such as "2026-12".
    #[serde(skip)]
    pub months: BTreeMap<String, u32>,
}
/// The month of a moment, by a display's own clock.
pub fn month(at: i64, tz: i64) -> String {
    let (y, m, _) = civil((at + tz * 60_000 - DAWN).div_euclid(DAY));
    format!("{y:04}-{m:02}")
}
/// The live log, followed as it grows.
#[derive(Default)]
struct Tail {
    tag: String,
    offset: u64,
    reader: Reader,
    last: i64,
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
                if row.len() > 26 && row[0] == b'<' && row[25] == b'>' {
                    self.last = std::str::from_utf8(&row[..26]).ok().and_then(runs::stamp).unwrap_or(self.last);
                }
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
pub struct Career {
    /// Without one, as in the simulator, nothing is kept.
    path: Option<String>,
    inner: Mutex<Inner>,
}
impl Career {
    pub fn open(mock: bool) -> Self {
        if mock {
            let saved = Saved { reading: READING, logs: BTreeMap::from([("sample".into(), sample(earnings::now()))]) };
            return Self { path: None, inner: Mutex::new(Inner { saved, ..Default::default() }) };
        }
        Self::at(".local/career-live.json")
    }
    /// The file only saves reading old logs again, so a damaged one is dropped.
    fn at(path: &str) -> Self {
        let saved = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .filter(|s| s.reading == READING)
            .unwrap_or_default();
        Self { path: Some(path.into()), inner: Mutex::new(Inner { saved, ..Default::default() }) }
    }
    fn live(&self, log: &Path) {
        let mut inner = self.inner.lock().unwrap();
        if let Err(e) = inner.live.follow(log)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error=%e, "Career: the game log could not be read");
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
                Err(e) => tracing::warn!(error=%e, "Career: an old log could not be read"),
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
            tracing::warn!(error=%e, "Career not saved");
        }
    }
    /// Everything read so far, how many old logs are still to read and how
    /// many were read.
    fn folded(&self, now: i64) -> (Folded, usize, usize) {
        let inner = self.inner.lock().unwrap();
        let mut events: Vec<Ev> = inner.saved.logs.values().flatten().cloned().collect();
        events.extend(inner.live.reader.events.iter().cloned());
        // The simulator's sample ends in a session that still goes on.
        let end = if self.path.is_none() { now } else { inner.live.last };
        let logs = inner.saved.logs.len() + usize::from(inner.live.last > 0);
        (fold(events, Some(end - end.rem_euclid(STEP)).filter(|at| *at > 0)), inner.left, logs)
    }
    /// Each ship the player had the controls of, and how many old logs are
    /// still to read.
    pub fn by_ship(&self, tz: i64, now: i64) -> (Vec<Flown>, usize) {
        let (f, left, _) = self.folded(now);
        let day = |at: i64| (at + tz * 60_000 - DAWN).div_euclid(DAY);
        let list = helmed(&f, &day)
            .into_iter()
            .map(|(class, s)| {
                let mut months = BTreeMap::new();
                for d in &s.days {
                    let (y, m, _) = civil(*d);
                    *months.entry(format!("{y:04}-{m:02}")).or_default() += 1;
                }
                Flown { class: class.into(), days: s.days.len(), jumps: s.jumps, first: s.first, last: s.last, months }
            })
            .collect();
        (list, left)
    }
    /// `tz` is how many minutes the asking display is ahead of UTC, which
    /// decides where a day starts. `name` turns a ship's class into its name.
    fn view(&self, tz: i64, now: i64, name: &dyn Fn(&str) -> String) -> Value {
        let (f, left, logs) = self.folded(now);
        let shift = tz * 60_000;
        let day = |at: i64| (at + shift - DAWN).div_euclid(DAY);
        let today = day(now);

        // Time played, by day and by hour of the clock.
        let mut days: BTreeMap<i64, Day> = BTreeMap::new();
        let (mut hours, mut total) = ([0i64; 24], 0i64);
        let mut hour_marks: Vec<Option<i64>> = vec![None; KINDS[0].steps.len()];
        for &(from, to) in &f.spans {
            let mut t = from;
            while t < to {
                let local = t + shift;
                let end = ((local.div_euclid(HOUR) + 1) * HOUR - shift).min(to);
                hours[local.div_euclid(HOUR).rem_euclid(24) as usize] += end - t;
                let d = days.entry(day(t)).or_default();
                if d.first == 0 {
                    d.first = t;
                }
                d.ms += end - t;
                for (mark, n) in hour_marks.iter_mut().zip(KINDS[0].steps) {
                    let goal = n * HOUR;
                    if mark.is_none() && total < goal && total + (end - t) >= goal {
                        *mark = Some(t + goal - total);
                    }
                }
                total += end - t;
                t = end;
            }
        }
        // Sessions: stretches on a server with no long break between.
        let mut sessions: Vec<(i64, i64, i64)> = vec![];
        for &(from, to) in &f.spans {
            match sessions.last_mut() {
                Some(s) if from - s.1 < BREAK => {
                    s.1 = s.1.max(to);
                    s.2 += to - from;
                }
                _ => sessions.push((from, to, to - from)),
            }
        }
        let mut titles: BTreeMap<&str, u32> = BTreeMap::new();
        for (at, title) in &f.done {
            days.entry(day(*at)).or_default().done += 1;
            *titles.entry(title.as_str()).or_default() += 1;
        }
        let ships = helmed(&f, &day);
        for (at, _) in &f.jumps {
            days.entry(day(*at)).or_default().jumps += 1;
        }
        // Days in a row.
        let played: Vec<i64> = days.iter().filter(|(_, d)| d.ms > 0).map(|(k, _)| *k).collect();
        let streaks = KINDS[2].steps;
        let mut streak_marks: Vec<Option<i64>> = vec![None; streaks.len()];
        let (mut run, mut best, mut best_end, mut before) = (0i64, 0i64, 0i64, None);
        for &d in &played {
            run = if before == Some(d - 1) { run + 1 } else { 1 };
            before = Some(d);
            if run > best {
                (best, best_end) = (run, d);
            }
            for (mark, n) in streak_marks.iter_mut().zip(streaks) {
                if mark.is_none() && run >= *n {
                    *mark = Some(days[&d].first);
                }
            }
        }
        let current = if before.is_some_and(|d| d >= today - 1) { run } else { 0 };

        // Places and the star systems among them. The game calls open space
        // by its system, as "Nyx" or "Nyx System", which is no place to list.
        let systems: BTreeSet<&str> = f.from.iter().filter_map(|(_, p)| p.strip_suffix(" System")).collect();
        let system = |place: &str| systems.get(place.strip_suffix(" System").unwrap_or(place)).copied();
        let mut places: BTreeMap<&str, (u32, i64)> = BTreeMap::new();
        let mut reached: BTreeMap<&str, i64> = BTreeMap::new();
        for (at, place) in &f.from {
            match system(place) {
                Some(s) => {
                    reached.entry(s).or_insert(*at);
                }
                None => places.entry(place.as_str()).or_insert((0, *at)).0 += 1,
            }
        }
        let sorted = |mut times: Vec<i64>| {
            times.sort_unstable();
            times
        };
        let ship_times = sorted(ships.values().map(|s| s.first).collect());
        let place_times = sorted(places.values().map(|p| p.1).collect());
        let day_times: Vec<i64> = played.iter().map(|d| days[d].first).collect();
        let done_times: Vec<i64> = f.done.iter().map(|d| d.0).collect();
        let jump_times: Vec<i64> = f.jumps.iter().map(|j| j.0).collect();
        let print_times: Vec<i64> = f.prints.iter().map(|p| p.0).collect();

        let mut timeline: Vec<(i64, &str, String)> = vec![];
        let ribbons: Vec<Value> = KINDS
            .iter()
            .map(|kind| {
                let (value, marks) = match kind.id {
                    "hours" => (total / HOUR, hour_marks.clone()),
                    "days" => (played.len() as i64, passed(&day_times, kind.steps)),
                    "streak" => (best, streak_marks.clone()),
                    "contracts" => (done_times.len() as i64, passed(&done_times, kind.steps)),
                    "jumps" => (jump_times.len() as i64, passed(&jump_times, kind.steps)),
                    "blueprints" => (print_times.len() as i64, passed(&print_times, kind.steps)),
                    "ships" => (ship_times.len() as i64, passed(&ship_times, kind.steps)),
                    "places" => (place_times.len() as i64, passed(&place_times, kind.steps)),
                    _ => (f.dead.len() as i64, passed(&f.dead, kind.steps)),
                };
                for (n, at) in kind.steps.iter().zip(&marks) {
                    if let Some(at) = at {
                        timeline.push((*at, "ribbon", (kind.say)(*n)));
                    }
                }
                let steps: Vec<Value> = kind.steps.iter().zip(&marks).map(|(n, at)| json!({"n":n,"at":at})).collect();
                // The streak counts the best run, so its next ribbon is from the run that goes on.
                let have = if kind.id == "streak" { current } else { value };
                json!({"id":kind.id,"name":kind.name,"value":value,"steps":steps,"have":have,
                    "next":kind.steps.iter().zip(&marks).find(|(_, at)| at.is_none()).map(|(n, _)| n)})
            })
            .collect();
        if let Some(&(at, _)) = f.spans.first() {
            timeline.push((at, "first", "First session in the logs".into()));
        }
        if let Some((at, class)) = f.jumps.first() {
            timeline.push((*at, "first", format!("First quantum jump, in the {}", name(class))));
        }
        if let Some((at, title)) = f.done.first() {
            timeline.push((*at, "first", format!("First contract finished: {title}")));
        }
        if let Some((at, print)) = f.prints.first() {
            timeline.push((*at, "first", format!("First blueprint: {print}")));
        }
        for (system, at) in &reached {
            timeline.push((*at, "system", format!("First route plotted in {system}")));
        }
        // Only the ships that stayed, or the list is all borrowed hulls.
        for (class, ship) in ships.iter().filter(|(_, s)| s.days.len() >= 5) {
            timeline.push((ship.first, "ship", format!("First time at the helm of the {}", name(class))));
        }
        timeline.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));

        let mut months: BTreeMap<(i64, i64), (i64, u32, u32, u32)> = BTreeMap::new();
        for (d, stats) in &days {
            let (y, m, _) = civil(*d);
            let month = months.entry((y, m)).or_default();
            month.0 += stats.ms;
            month.1 += stats.done;
            month.2 += stats.jumps;
            month.3 += u32::from(stats.ms > 0);
        }
        let mut weekdays = [0i64; 7];
        for (d, stats) in &days {
            // The first day of 1970 was a Thursday. Sunday is 0.
            weekdays[(d + 4).rem_euclid(7) as usize] += stats.ms;
        }
        let mut fleet: Vec<(&&str, &Ship)> = ships.iter().collect();
        fleet.sort_by_key(|(class, s)| (std::cmp::Reverse((s.days.len(), s.jumps, s.helm)), **class));
        let mut ports: Vec<(&&str, &(u32, i64))> = places.iter().collect();
        ports.sort_by_key(|(place, p)| (std::cmp::Reverse(p.0), **place));
        let mut most: Vec<(&&str, &u32)> = titles.iter().collect();
        most.sort_by_key(|(title, n)| (std::cmp::Reverse(**n), **title));
        let top = |pick: fn(&Day) -> i64| days.iter().max_by_key(|(d, s)| (pick(s), **d)).filter(|(_, s)| pick(s) > 0);
        let longest = sessions.iter().max_by_key(|s| s.2);
        json!({
            "first":f.spans.first().map(|s| s.0),
            "today":date(today),"logs":logs,"left":left,
            "totals":{"played":total,"sessions":sessions.len(),"days":played.len(),
                "span":played.first().map(|d| today - d + 1),
                "done":f.done.len(),"jumps":f.jumps.len(),"prints":f.prints.len(),"ships":ships.len(),
                "places":places.len(),"systems":reached.len(),"deaths":f.dead.len(),"claims":f.claims,"servers":f.joins},
            "days":days.iter().map(|(d, s)| json!({"d":date(*d),"ms":s.ms,"done":s.done,"jumps":s.jumps})).collect::<Vec<_>>(),
            "months":months.iter().map(|((y, m), s)| json!({"y":y,"m":m,"ms":s.0,"done":s.1,"jumps":s.2,"days":s.3})).collect::<Vec<_>>(),
            "hours":hours,"weekdays":weekdays,
            "ribbons":ribbons,
            "ships":fleet.iter().map(|(class, s)| json!({"name":name(class),"jumps":s.jumps,"helm":s.helm,
                "days":s.days.len(),"first":s.first,"last":s.last})).collect::<Vec<_>>(),
            "places":ports.iter().take(8).map(|(place, p)| json!({"name":place,"n":p.0})).collect::<Vec<_>>(),
            "systems":reached.keys().collect::<Vec<_>>(),
            "contracts":most.iter().take(6).map(|(title, n)| json!({"title":title,"n":n})).collect::<Vec<_>>(),
            "records":{
                "session":longest.map(|s| json!({"ms":s.2,"at":s.0})),
                "day":top(|s| s.ms).map(|(d, s)| json!({"ms":s.ms,"d":date(*d)})),
                "done":top(|s| i64::from(s.done)).map(|(d, s)| json!({"n":s.done,"d":date(*d)})),
                "jumps":top(|s| i64::from(s.jumps)).map(|(d, s)| json!({"n":s.jumps,"d":date(*d)})),
                "streak":(best > 0).then(|| json!({"n":best,"d":date(best_end)})),
                "current":current,
            },
            "timeline":timeline.iter().take(120).map(|(at, kind, text)| json!({"at":at,"kind":kind,"text":text})).collect::<Vec<_>>(),
        })
    }
}
/// A made-up five months for the simulator, the same on every start, ending
/// in a session that goes on now.
fn sample(now: i64) -> Vec<Ev> {
    const SHIPS: [&str; 9] = [
        "RSI_Aurora_GS_MR",
        "AEGS_Avenger_Titan",
        "DRAK_Cutlass_Black",
        "MISC_Prospector",
        "DRAK_Vulture",
        "ANVL_Hornet_F7C_Mk2",
        "ARGO_RAFT",
        "DRAK_Corsair",
        "ARGO_MOTH",
    ];
    const PLACES: [&str; 16] = [
        "Area18",
        "Baijini Point",
        "Stanton System",
        "Everus Harbor",
        "Port Tressler",
        "Seraphim Station",
        "Orison",
        "New Babbage",
        "Grim HEX",
        "Stanton Gateway",
        "Pyro System",
        "Orbituary",
        "Checkmate",
        "Nyx Gateway",
        "Nyx System",
        "Levski",
    ];
    const TITLES: [&str; 5] =
        ["Retake Boarded Vessel", "Ship In Distress", "Salvage Claim", "Courier Run", "Clear The Outpost"];
    const SPAN: u64 = 150;
    const MIN: i64 = 60_000;
    let mut seed = 20_261_225u64;
    let mut roll = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let today = now.div_euclid(DAY);
    let (mut out, mut id, mut prints) = (vec![], 0u32, 0u32);
    for back in (0..SPAN).rev() {
        // The last days are all played, so a run of days goes on.
        if back > 5 && roll(100) >= 62 {
            continue;
        }
        let age = SPAN - back;
        // Evenings in the Americas.
        let mut t = (today - back as i64) * DAY + (1 + roll(3) as i64) * HOUR + roll(60) as i64 * MIN;
        for _ in 0..1 + roll(3) {
            let len = (35 + roll(70) as i64) * MIN;
            // Nothing in the hour before now, which the session that goes on takes.
            if t + len > now - 55 * MIN {
                break;
            }
            let ship = SHIPS[((age * SHIPS.len() as u64 / SPAN) + roll(2)).min(SHIPS.len() as u64 - 1) as usize];
            let place = PLACES[((age * PLACES.len() as u64 / SPAN) + roll(3)).min(PLACES.len() as u64 - 1) as usize];
            out.push(Ev::On { at: t });
            out.push(Ev::From { at: t + MIN, place: place.into() });
            let mut c = t + 4 * MIN;
            while c + 11 * MIN < t + len {
                id += 1;
                let mission = format!("sample-{id}");
                out.push(Ev::Took { at: c, id: mission.clone(), title: TITLES[roll(5) as usize].into() });
                out.push(Ev::Jump { at: c + 3 * MIN, ship: ship.into() });
                out.push(Ev::Jump { at: c + 8 * MIN, ship: ship.into() });
                if roll(100) < 86 {
                    out.push(Ev::Done { at: c + 10 * MIN, id: mission });
                    if roll(6) == 0 && prints < 40 {
                        prints += 1;
                        out.push(Ev::Print { at: c + 10 * MIN + 3000, name: format!("Sample blueprint {prints}") });
                    }
                }
                c += (11 + roll(8) as i64) * MIN;
            }
            out.push(Ev::Helm { at: t + len - MIN, ship: ship.into() });
            if roll(14) == 0 {
                out.push(Ev::Dead { at: t + len / 2 });
            }
            if roll(30) == 0 {
                out.push(Ev::Claim { at: t + len / 2 + MIN });
            }
            out.push(Ev::Off { at: t + len });
            t += len + (2 + roll(5) as i64) * MIN;
        }
    }
    out.push(Ev::On { at: now - 50 * MIN });
    out.push(Ev::Helm { at: now - 20 * MIN, ship: "ARGO_MOTH".into() });
    out
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    /// How many minutes the display's clock is ahead of UTC.
    tz: Option<i64>,
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
}
pub async fn get(State(app): State<Arc<App>>, Query(ask): Query<Ask>) -> Result<Response, StatusCode> {
    let tz = ask.tz.unwrap_or(0);
    if !(-840..=840).contains(&tz) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let now = earnings::now();
    let mut view = app.career.view(tz, now, &|class| incidents::ship(&app, class));
    let mark = crate::fixed::mark(&view);
    if ask.seen.as_deref() == Some(&mark) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    view["mark"] = mark.into();
    // After the mark, as the time alone is no news.
    view["now"] = now.into();
    Ok(Json(view).into_response())
}
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    tokio::spawn(async move {
        // Mission runs reads the same folder first. This waits its turn.
        tokio::time::sleep(Duration::from_secs(20)).await;
        for turn in 0u32.. {
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let log = &game::log();
                state.career.live(log);
                // Old logs a batch at a time until all are read, then a look once a minute.
                if turn == 0 || state.career.inner.lock().unwrap().left > 0 || turn.is_multiple_of(12) {
                    state.career.backups(&log.with_file_name("logbackups"));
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
    fn plain(class: &str) -> String {
        class.replace('_', " ")
    }
    fn career(events: Vec<Ev>) -> Career {
        let saved = Saved { reading: READING, logs: BTreeMap::from([("a".into(), events)]) };
        Career { path: None, inner: Mutex::new(Inner { saved, ..Default::default() }) }
    }
    fn at(text: &str) -> i64 {
        earnings::stamp(text).unwrap()
    }
    #[test]
    fn the_sample_log_is_read() {
        let mut reader = Reader::default();
        for row in SAMPLE.lines() {
            if reader.wants(row.as_bytes()) {
                reader.observe(row);
            }
        }
        let count = |pick: fn(&Ev) -> bool| reader.events.iter().filter(|e| pick(e)).count();
        // Two arrivals, by the ship's class without its number.
        assert_eq!(count(|e| matches!(e, Ev::Jump { ship, .. } if ship == "DRAK_Corsair")), 2);
        // Another client's hands on a ship are not the player's.
        assert_eq!(count(|e| matches!(e, Ev::Helm { .. })), 1);
        // A death said twice within seconds is one.
        assert_eq!(count(|e| matches!(e, Ev::Dead { .. })), 1);
        // A route plotted again from the same place is no news.
        let from: Vec<&str> =
            reader.events.iter().filter_map(|e| if let Ev::From { place, .. } = e { Some(place.as_str()) } else { None }).collect();
        assert_eq!(from, ["Levski", "Nyx System", "Levski"]);
        assert_eq!(count(|e| matches!(e, Ev::Claim { .. })), 1);
        // One contract finished, though the log says its end three times.
        assert_eq!(count(|e| matches!(e, Ev::Done { .. })), 1);
        assert_eq!(count(|e| matches!(e, Ev::Took { title, .. } if title == "Retake Boarded Vessel")), 1);
        assert_eq!(count(|e| matches!(e, Ev::On { .. })), 1);
        assert_eq!(count(|e| matches!(e, Ev::Off { .. })), 1);
    }
    #[test]
    fn a_night_past_midnight_is_one_day() {
        // 22:00 to 02:00 in a place six hours behind UTC.
        let events = vec![Ev::On { at: at("2026-12-02T04:00:00.000Z") }, Ev::Off { at: at("2026-12-02T08:00:00.000Z") }];
        let view = career(events).view(-360, at("2026-12-02T20:00:00.000Z"), &plain);
        assert_eq!(view["days"].as_array().unwrap().len(), 1);
        assert_eq!(view["days"][0]["d"], "2026-12-01");
        assert_eq!(view["days"][0]["ms"], 4 * HOUR);
        // Two hours before midnight and two after, by the clock on the wall.
        assert_eq!(view["hours"][22], HOUR);
        assert_eq!(view["hours"][1], HOUR);
        assert_eq!(view["hours"][2], 0);
        // 1 December 2026 was a Tuesday.
        assert_eq!(view["weekdays"][2], 4 * HOUR);
        assert_eq!(view["today"], "2026-12-02");
        assert_eq!(view["totals"]["span"], 2);
    }
    #[test]
    fn ribbons_carry_the_day_they_were_earned() {
        let start = at("2026-11-01T18:00:00.000Z");
        let mut events = vec![];
        // Four days in a row of three hours, then one after a gap.
        for d in [0, 1, 2, 3, 6] {
            let t = start + d * DAY;
            events.push(Ev::On { at: t });
            events.push(Ev::Off { at: t + 3 * HOUR });
            for n in 0..3 {
                let id = format!("{d}-{n}");
                events.push(Ev::Took { at: t + n * HOUR, id: id.clone(), title: "Courier Run".into() });
                events.push(Ev::Done { at: t + n * HOUR + 60_000, id: id.clone() });
                // The same end in the next log is not a second contract.
                events.push(Ev::Done { at: t + n * HOUR + 61_000, id });
                // An end with no contract accepted is not counted.
                events.push(Ev::Done { at: t + n * HOUR + 62_000, id: format!("other {d}-{n}") });
                events.push(Ev::Jump { at: t + n * HOUR + 120_000, ship: "MISC_Prospector".into() });
            }
            events.push(Ev::Helm { at: t + 2 * HOUR, ship: "MISC_Prospector".into() });
            events.push(Ev::From { at: t, place: if d == 6 { "Pyro System".into() } else { "Levski".into() } });
        }
        // A ride in another's ship and a wreck boarded are not ships flown.
        events.push(Ev::Jump { at: start + 600_000, ship: "RSI_Polaris".into() });
        events.push(Ev::Helm { at: start + 700_000, ship: "DRAK_Corsair_Unmanned_Salvage".into() });
        let view = career(events).view(0, start + 6 * DAY + 4 * HOUR, &plain);
        let ribbon = |id: &str| view["ribbons"].as_array().unwrap().iter().find(|r| r["id"] == id).unwrap().clone();
        // The tenth hour is the first of the fourth day.
        assert_eq!(view["totals"]["played"], 15 * HOUR);
        assert_eq!(ribbon("hours")["steps"][0], json!({"n":10,"at":start + 3 * DAY + HOUR}));
        assert_eq!(ribbon("hours")["next"], 50);
        assert_eq!(ribbon("contracts")["value"], 15);
        assert_eq!(ribbon("contracts")["steps"][0]["at"], start + 3 * DAY + 60_000);
        // Three in a row on the third day. The best run was four, and one goes on.
        assert_eq!(ribbon("streak")["steps"][0]["at"], start + 2 * DAY);
        assert_eq!(ribbon("streak")["value"], 4);
        assert_eq!(ribbon("streak")["have"], 1);
        assert_eq!(view["records"]["streak"], json!({"n":4,"d":"2026-11-04"}));
        assert_eq!(view["records"]["current"], 1);
        assert_eq!(view["records"]["done"]["n"], 3);
        // Open space is a system reached, not a place.
        assert_eq!(view["systems"], json!(["Pyro"]));
        assert_eq!(view["places"], json!([{"name":"Levski","n":4}]));
        let told: Vec<&str> = view["timeline"].as_array().unwrap().iter().filter_map(|t| t["text"].as_str()).collect();
        assert_eq!(view["ships"][0]["name"], "MISC Prospector");
        assert_eq!(view["ships"][0]["days"], 5);
        assert_eq!(view["ships"].as_array().unwrap().len(), 1);
        assert_eq!(view["totals"]["jumps"], 16);
        assert!(told.contains(&"First time at the helm of the MISC Prospector"), "{told:?}");
        assert_eq!(view["contracts"], json!([{"title":"Courier Run","n":15}]));
        assert!(told.contains(&"10 contracts finished"), "{told:?}");
        assert!(told.contains(&"First quantum jump, in the MISC Prospector"), "{told:?}");
        assert!(told.contains(&"First route plotted in Pyro"), "{told:?}");
        assert_eq!(view["months"], json!([{"y":2026,"m":11,"ms":15 * HOUR,"done":15,"jumps":16,"days":5}]));
    }
    #[test]
    fn the_simulator_has_a_career() {
        let now = at("2026-12-25T18:10:00.000Z");
        let view = career(sample(now)).view(-360, now, &plain);
        assert!(view["totals"]["played"].as_i64().unwrap() > 100 * HOUR);
        assert!(view["totals"]["done"].as_i64().unwrap() > 250);
        assert_eq!(view["totals"]["ships"], 9);
        assert!(view["records"]["current"].as_i64().unwrap() >= 5);
        // The same again is the same, so a display that asks twice gets no news.
        assert_eq!(view, career(sample(now)).view(-360, now + 1000, &plain));
        assert!(!view.to_string().contains("sample-"), "mission ids stay on the server");
    }
    #[test]
    fn dates() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!((KINDS[3].say)(1000), "1,000 contracts finished");
        assert_eq!(group(999), "999");
        assert_eq!(date(at("2024-02-29T00:00:00.000Z") / DAY), "2024-02-29");
        assert_eq!(date(at("2026-12-25T23:59:59.000Z") / DAY), "2026-12-25");
    }
    /// The player's own logs, for a look at real numbers:
    /// `cargo test career::tests::local_logs -- --ignored --nocapture`.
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
        eprintln!("{} events in {:?}", events.len(), started.elapsed());
        // A ship's name as the pages show it for one the Hangar does not have.
        let bare = |class: &str| class.split_once('_').map_or(class, |c| c.1).replace('_', " ");
        let view = career(events).view(-360, earnings::now(), &bare);
        let out = std::env::var("CAREER_OUT").unwrap_or_default();
        if !out.is_empty() {
            fs::write(out, serde_json::to_vec_pretty(&view).unwrap()).unwrap();
        }
        eprintln!("{}", serde_json::to_string_pretty(&view["totals"]).unwrap());
        eprintln!("{}", serde_json::to_string_pretty(&view["records"]).unwrap());
    }
}
