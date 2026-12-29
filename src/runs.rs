//! How the player's contracts go: how long each kind takes, how often it
//! works and what it gives. The game shows a contract only while it is held.
//! This reads the same notices from the game's own logs, old ones included,
//! and adds them up. Nothing here is typed in, and nothing reaches the game.
use crate::{App, contracts, control::Access, drivers, game, earnings, handins, links, names, past, pickup};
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
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

const SAMPLE: &str = include_str!("../examples/runs/Game.log.txt");
const NOTICE: &str = " [Notice] <SHUDEvent_OnNotification> Added notification \"";
/// Raised when the old logs hold something new to read.
const READING: u32 = 3;
/// How far back old logs are read.
const REACH: Duration = Duration::from_secs(400 * 86_400);
/// A blueprint follows the contract that gave it within seconds.
const REWARD: i64 = 15_000;
/// Play with a longer break than this is another session.
const BREAK: i64 = 30 * 60_000;
/// A time over this is a contract that sat through a night, not a run.
const LONGEST: i64 = 6 * 3_600_000;
/// Old logs read in one go, so the newest are counted soon.
const BATCH: usize = 12;
const CHUNK: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum How {
    Done,
    Failed,
    /// Abandoned, withdrawn or expired.
    Left,
    /// The log says it ended, and not how.
    Ended,
}
/// What one line of a log says. Mission ids stay in the file on this PC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "lowercase")]
pub(crate) enum Ev {
    Took { at: i64, id: String, title: String, tags: Vec<String> },
    /// The contract in the game files that a mission was made from.
    Kind {
        at: i64,
        id: String,
        kind: String,
        /// What the files call it, such as "Adagio_Nyx_Lawful_Salvage_Hard".
        #[serde(default)]
        name: String,
    },
    Closed { at: i64, id: String, how: How },
    Print { at: i64, name: String },
    /// Joined a server.
    On { at: i64 },
    /// Left it, or the log ended.
    Off { at: i64 },
    /// A place the log names as the player's own. `inside` when it is from
    /// opening an inventory there, and not from plotting a route.
    Spot {
        at: i64,
        #[serde(flatten)]
        spot: pickup::Spot,
        inside: bool,
    },
    /// Something only one system has.
    Law { at: i64, system: String },
    /// A jump ended.
    Moved { at: i64 },
    /// A route was set, from where the log did not say.
    Set { at: i64 },
    Dead { at: i64 },
    /// What a contract asks for next, in the words the player sees.
    Step { at: i64, id: String, text: String },
    /// "Awarded N aUEC", which the game logged until 3 November. `n` is its
    /// number in the queue, as several can come at once.
    Paid { at: i64, paid: i64, n: i64 },
    /// Goods sold at a terminal, in whole SCU.
    Sold { at: i64, name: String, scu: i64, paid: i64, shop: String },
    /// The terminal turned the last one down.
    Refused { at: i64 },
    /// The game's own average as a level closed, with the time it stands for.
    Level { at: i64, fps: f32, secs: i64 },
    /// Which version wrote this log.
    Build { at: i64, name: String },
    /// Goods a terminal had for sale, each with its largest box in SCU.
    Stock { at: i64, shop: String, goods: BTreeMap<String, u32> },
}
impl Ev {
    pub(crate) fn at(&self) -> i64 {
        match self {
            Ev::Took { at, .. }
            | Ev::Kind { at, .. }
            | Ev::Closed { at, .. }
            | Ev::Print { at, .. }
            | Ev::On { at }
            | Ev::Off { at }
            | Ev::Spot { at, .. }
            | Ev::Law { at, .. }
            | Ev::Moved { at }
            | Ev::Set { at }
            | Ev::Dead { at }
            | Ev::Step { at, .. }
            | Ev::Paid { at, .. }
            | Ev::Sold { at, .. }
            | Ev::Refused { at }
            | Ev::Level { at, .. }
            | Ev::Build { at, .. }
            | Ev::Stock { at, .. } => *at,
        }
    }
}
fn field<'a>(row: &'a str, key: &str, end: char) -> Option<&'a str> {
    Some(row.split_once(key)?.1.split_once(end)?.0)
}
pub(crate) fn stamp(row: &str) -> Option<i64> {
    let s = row.strip_prefix('<')?.split_once('>')?.0;
    (s.len() <= 32 && s.ends_with('Z')).then(|| earnings::stamp(s)).flatten()
}
/// Reads one log, line by line.
#[derive(Default)]
pub(crate) struct Reader {
    pub(crate) events: Vec<Ev>,
    /// A notice whose text goes on in the next line.
    open: Option<(i64, String, u8)>,
    kinds: BTreeSet<String>,
    on: bool,
    /// Pictures drawn in the level whose figures are being read.
    frames: f64,
}
impl Reader {
    /// Few lines are about contracts. The rest is looked at no further.
    pub(crate) fn wants(&self, row: &[u8]) -> bool {
        self.open.is_some()
            || row.get(26..).is_some_and(|r| {
                [
                    &b" [Notice] <SHUDEvent_On"[..],
                    b" [Notice] <MissionEnded>",
                    b" [Notice] <EndMission>",
                    b" [Notice] <CLocalMissionPhaseMarker::Cr",
                    b" [Notice] <Join PU>",
                    b" [Notice] <Channel Disconnected>",
                    b" [Notice] <RequestLocationInventory>",
                    b" [Notice] <Calculate Route>",
                    b" [Notice] <Player Selected Quantum Target",
                    b" [Notice] <Quantum Drive Arrived",
                    b" [Notice] <QT Replica Abort In Flight>",
                    b" [Notice] <[ActorState] Dead>",
                    b" [Notice] <CEntityComponentCommodityUIProvider::SendCommoditySell",
                    b" [Notice] <CEntityComponentCommodityUIProvider::LoadShopInv",
                    b" [Error] <CEntityComponentCommodityUIProvider::RmToken_CommodityT",
                    b" FileVersion: ",
                    b" Frames ",
                    b" CPU (WholeFrame) ",
                ]
                .iter()
                .any(|kind| r.starts_with(kind))
            })
    }
    /// Whether the log has joined a server and not left it.
    pub(crate) fn online(&self) -> bool {
        self.on
    }
    pub(crate) fn observe(&mut self, row: &str) {
        if let Some((at, mut text, lines)) = self.open.take() {
            let rest = row.split_once('>').map_or(row, |(_, rest)| rest);
            text.push(' ');
            text.push_str(rest);
            if text.contains("] to queue.") {
                self.notice(at, &text);
                return;
            }
            if lines < 3 && !row.contains(" [Notice] ") {
                self.open = Some((at, text, lines + 1));
                return;
            }
        }
        let Some(at) = stamp(row) else { return };
        if let Some((_, text)) = row.split_once(NOTICE) {
            if text.contains("] to queue.") {
                self.notice(at, text);
            } else if ["Contract ", "Received ", "New Objective"].iter().any(|s| text.starts_with(s)) {
                self.open = Some((at, text.to_owned(), 0));
            }
        } else if row.contains("[Notice] <CLocalMissionPhaseMarker::CreateMarker> ") {
            if let (Some(id), Some(kind)) =
                (field(row, "missionId [", ']'), field(row, "contractDefinitionId[", ']'))
                && id.len() == 36
                && kind.len() == 36
                && self.kinds.insert(id.into())
            {
                let name = field(row, ", contract [", ']').unwrap_or_default();
                let name = if name.len() <= 96 { name } else { "" };
                self.events.push(Ev::Kind { at, id: id.into(), kind: kind.into(), name: name.into() });
            }
        } else if row.contains("[Notice] <MissionEnded> ") {
            let how = match field(row, "mission_state MISSION_STATE_", ' ') {
                Some("COMPLETED") => How::Done,
                Some("FAILED") => How::Failed,
                Some("WITHDRAWN" | "EXPIRED") => How::Left,
                _ => How::Ended,
            };
            if let Some(id) = field(row, "mission_id ", ' ') {
                self.events.push(Ev::Closed { at, id: id.into(), how });
            }
        } else if row.contains("[Notice] <EndMission> ") {
            let how = match field(row, "CompletionType[", ']') {
                Some("Complete") => How::Done,
                Some("Fail") => How::Failed,
                Some("Abandon") => How::Left,
                _ => How::Ended,
            };
            if let Some(id) = field(row, "MissionId[", ']') {
                self.events.push(Ev::Closed { at, id: id.into(), how });
            }
        } else if row.contains("[Notice] <Join PU> ") {
            self.on = true;
            self.events.push(Ev::On { at });
            if let Some(system) = field(row, "locationId[", ']').and_then(pickup::region) {
                self.events.push(Ev::Law { at, system: system.into() });
            }
        } else if row.contains("[Notice] <Channel Disconnected> ")
            // The game also closes its own menu's channel. That is no logout.
            && row.contains(" gamerules=\"SC_Default\" ")
            && self.on
        {
            self.on = false;
            self.events.push(Ev::Off { at });
        } else if row.contains("<CEntityComponentCommodityUIProvider::") {
            self.terminal(at, row);
        } else if let Some(name) = row.get(26..).and_then(|r| r.strip_prefix(" FileVersion: ")) {
            if name.len() <= 32 && name.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                self.events.push(Ev::Build { at, name: name.into() });
            }
        } else if let Some(n) = row.get(26..).and_then(|r| r.strip_prefix(" Frames ")) {
            self.frames = n.trim_start_matches([' ', ':']).parse().unwrap_or(0.);
        } else if let Some(rest) = row.get(26..).and_then(|r| r.strip_prefix(" CPU (WholeFrame) ")) {
            let fps = rest.trim_start_matches([' ', ':']).split(' ').next().and_then(|n| n.parse::<f64>().ok());
            let frames = std::mem::take(&mut self.frames);
            if let Some(fps) = fps.filter(|f| (1. ..1000.).contains(f) && frames > 0.) {
                self.events.push(Ev::Level { at, fps: fps as f32, secs: (frames / fps) as i64 });
            }
        } else {
            self.place(at, row);
        }
    }
    /// Lines of a terminal that trades in goods.
    fn terminal(&mut self, at: i64, row: &str) {
        if row.contains("::LoadShopInventoryData::") {
            let (Some(shop), Some(good)) = (field(row, " shopName[", ']'), field(row, " commodityName[ResourceType.", ']')) else {
                return;
            };
            let sizes = row.split(" boxSize[").skip(1).filter_map(|s| s.split(']').next()?.parse::<u32>().ok());
            let Some(largest) = sizes.max().filter(|_| shop.len() <= 96 && good.len() <= 64) else { return };
            // One look at a terminal is dozens of lines, each good many times.
            if let Some(Ev::Stock { at: was, shop: old, goods }) = self.events.last_mut()
                && *old == shop
                && at - *was < 60_000
            {
                goods.insert(good.into(), largest);
            } else {
                self.events.push(Ev::Stock { at, shop: shop.into(), goods: BTreeMap::from([(good.into(), largest)]) });
            }
            return;
        }
        let time = row.strip_prefix('<').and_then(|r| r.split_once('>')).map_or("", |r| r.0);
        match earnings::trade(time, row) {
            Some(e) if e.kind == earnings::Kind::Cargo => {
                let shop = field(row, " shopName[", ']').filter(|s| s.len() <= 96).unwrap_or_default().to_owned();
                self.events.push(Ev::Sold { at, name: e.label, scu: e.count, paid: e.amount, shop });
            }
            Some(e) if e.kind == earnings::Kind::Refused => self.events.push(Ev::Refused { at }),
            _ => {}
        }
    }
    /// Lines that tell where the player is, for the place of a pickup.
    fn place(&mut self, at: i64, row: &str) {
        let rest = row.get(26..).and_then(|r| r.strip_prefix(" [Notice] <")).unwrap_or_default();
        if rest.starts_with("RequestLocationInventory>") {
            // "Location[Nyx_Levski] [Team_...", and some names hold a bracket of their own.
            if let Some(spot) = field(row, " for Location[", ']').and_then(pickup::Spot::filed) {
                self.spot(at, spot, true);
            }
        } else if rest.starts_with("Calculate Route>") {
            let name = row.split_once("Projected Start Location is ").and_then(|(_, r)| r.split_once(" for route to destination"));
            if let Some(spot) = name.and_then(|(name, _)| pickup::Spot::shown(name)) {
                match self.events.last_mut() {
                    // The same moment as setting the route, which the place now says
                    // better. Career counts these, so the list never gets shorter.
                    Some(last @ Ev::Set { .. }) if at - last.at() < 3000 => *last = Ev::Spot { at, spot, inside: false },
                    _ => self.spot(at, spot, false),
                }
            }
        } else if rest.starts_with("Player Selected Quantum Target") {
            if !matches!(self.events.last(), Some(Ev::Spot { at: was, inside: false, .. }) if at - was < 3000) {
                self.events.push(Ev::Set { at });
            }
        } else if rest.starts_with("Quantum Drive Arrived") || rest.starts_with("QT Replica Abort In Flight>") {
            self.events.push(Ev::Moved { at });
        } else if rest.starts_with("[ActorState] Dead>") {
            self.events.push(Ev::Dead { at });
        }
    }
    fn spot(&mut self, at: i64, spot: pickup::Spot, inside: bool) {
        // The game says these many times over. The last of a row is as good as all.
        if let [.., Ev::Spot { spot: a, inside: x, .. }, Ev::Spot { at: was, spot: b, inside: y }] = &mut self.events[..]
            && *a == spot
            && *b == spot
            && (*x, *y) == (inside, inside)
        {
            *was = at;
            return;
        }
        self.events.push(Ev::Spot { at, spot, inside });
    }
    /// One notification the game queued. `text` starts at its first word.
    fn notice(&mut self, at: i64, text: &str) {
        // Titles can hold quotes and colons, so the end is the queue number.
        let Some((body, meta)) = text
            .split_once("] to queue.")
            .and_then(|(head, meta)| Some((head.rsplit_once("\" [")?.0, meta)))
        else {
            return;
        };
        let body = body.trim().trim_end_matches(':').trim();
        let Some((kind, body)) = body.split_once(": ") else {
            let paid = body.strip_prefix("Awarded ").and_then(|b| b.strip_suffix(" aUEC"));
            if let Some(paid) = paid.and_then(|n| n.replace(',', "").parse().ok()).filter(|n| (1..1000000000000i64).contains(n)) {
                let n = meta_number(text).unwrap_or(0);
                self.events.push(Ev::Paid { at, paid, n });
                return;
            }
            let law = body.strip_prefix("Entered ").and_then(|b| b.strip_suffix(" Jurisdiction"));
            if let Some(system) = law.and_then(pickup::law) {
                self.events.push(Ev::Law { at, system: system.into() });
            }
            return;
        };
        if kind == "Received Blueprint" {
            let name = names::untagged(&contracts::title(body).0);
            if !name.is_empty() {
                self.events.push(Ev::Print { at, name });
            }
            return;
        }
        let Some(id) = field(meta, "MissionId: [", ']').filter(|id| id.len() == 36) else {
            return;
        };
        let id = id.to_owned();
        match kind {
            "Contract Accepted" => {
                let (title, tags) = contracts::title(body);
                if !title.is_empty() {
                    self.events.push(Ev::Took { at, id, title, tags });
                }
            }
            "New Objective" => {
                let text = body.trim().trim_end_matches(['.', ':']).trim();
                if !text.is_empty() && text.len() <= 200 {
                    self.events.push(Ev::Step { at, id, text: text.into() });
                }
            }
            "Contract Complete" => self.events.push(Ev::Closed { at, id, how: How::Done }),
            "Contract Failed" => self.events.push(Ev::Closed { at, id, how: How::Failed }),
            "Contract Withdrawn" => self.events.push(Ev::Closed { at, id, how: How::Left }),
            _ => {}
        }
    }
}
/// The number a notice has in the queue: `... aUEC: " [41] to queue.`
fn meta_number(text: &str) -> Option<i64> {
    text.split_once("] to queue.")?.0.rsplit_once('[')?.1.parse().ok()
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
    if reader.on
        && let Some(at) = std::str::from_utf8(&last).ok().and_then(stamp)
    {
        reader.events.push(Ev::Off { at });
    }
    Ok(reader.events)
}
/// One contract from the time it was taken.
#[derive(Clone, Debug)]
struct Run {
    id: String,
    title: String,
    tags: Vec<String>,
    kind: Option<String>,
    /// How hard the files say it is, when their name for it says so.
    tier: Option<&'static str>,
    start: i64,
    /// When the game last announced it.
    seen: i64,
    end: Option<(i64, How)>,
    prints: Vec<String>,
    /// Time off the server while it was held.
    away: i64,
    /// Where the player accepted it.
    place: Option<pickup::Place>,
    /// What it asked for, and when.
    steps: Vec<(i64, String)>,
    /// What this very one paid, and when.
    pay: Option<(i64, i64)>,
}
impl Run {
    /// How long it took, for one that was finished in one go.
    fn took(&self) -> Option<i64> {
        let (end, how) = self.end?;
        let time = end - self.start - self.away;
        (how == How::Done && (1..LONGEST).contains(&time)).then_some(time)
    }
    fn how(&self) -> Option<How> {
        self.end.map(|e| e.1)
    }
}
#[derive(Default)]
struct Folded {
    /// Oldest first.
    runs: Vec<Run>,
    /// Stretches on a server.
    spans: Vec<(i64, i64)>,
}
/// Put the lines of all logs together. `end` closes a stretch the newest log
/// leaves open, which is the last moment that log knows of. `told` are the
/// places the telemetry gave.
fn fold(mut events: Vec<Ev>, end: Option<i64>, told: &pickup::Notes) -> Folded {
    events.sort_by_key(Ev::at);
    let mut places = pickup::places(&events);
    let mut runs: Vec<Run> = vec![];
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut kinds: HashMap<String, (String, Option<&'static str>)> = HashMap::new();
    let mut spans = vec![];
    let (mut on, mut off): (Option<i64>, Option<i64>) = (None, None);
    for e in events {
        match e {
            Ev::Took { at, id, title, tags } => {
                if let Some(&n) = by_id.get(&id) {
                    // A contract that carried over is announced again on login.
                    runs[n].seen = at;
                    continue;
                }
                by_id.insert(id.clone(), runs.len());
                // What the game itself said goes before what its log adds up to. A
                // login announces a held contract again, which is no pickup.
                let place = told.get(&id).filter(|(then, _)| *then == at).map(|(_, p)| p.clone()).or_else(|| places.remove(&id));
                let (kind, tier) = kinds.get(&id).cloned().unzip();
                runs.push(Run { id: id.clone(), steps: vec![], pay: None, title, tags, kind, tier: tier.flatten(), start: at, seen: at, end: None, prints: vec![], away: 0, place });
            }
            Ev::Kind { id, kind, name, .. } => {
                if let Some(&n) = by_id.get(&id) {
                    if runs[n].kind.is_none() {
                        runs[n].tier = tier(&name);
                        runs[n].kind = Some(kind);
                    }
                } else {
                    kinds.entry(id).or_insert((kind, tier(&name)));
                }
            }
            Ev::Closed { at, id, how } => {
                let Some(run) = by_id.get(&id).map(|&n| &mut runs[n]) else {
                    continue;
                };
                match run.end {
                    None => run.end = Some((at, how)),
                    // The log says the same end up to three times. One of them knows how.
                    Some((old, How::Ended)) if how != How::Ended && at - old < 10_000 => {
                        run.end = Some((old, how));
                    }
                    _ => {}
                }
            }
            Ev::Step { at, id, text } => {
                if let Some(run) = by_id.get(&id).map(|&n| &mut runs[n])
                    && run.end.is_none()
                    && run.steps.last().is_none_or(|s| s.1 != text)
                {
                    run.steps.push((at, text));
                }
            }
            Ev::Print { at, name } => {
                // The game does not name the contract, so two of them give no answer.
                let mut near = runs.iter_mut().filter(|r| {
                    r.end.is_some_and(|(end, how)| how == How::Done && (0..=REWARD).contains(&(at - end)))
                });
                if let (Some(one), None) = (near.next(), near.next())
                    && !one.prints.contains(&name)
                {
                    one.prints.push(name);
                }
            }
            Ev::On { at } => {
                if let Some(left) = off.take() {
                    for r in runs.iter_mut().filter(|r| r.end.is_none()) {
                        r.away += at - left.max(r.start);
                    }
                }
                on.get_or_insert(at);
            }
            Ev::Off { at } => {
                if let Some(start) = on.take() {
                    spans.push((start, at));
                    off = Some(at);
                }
            }
            _ => {}
        }
    }
    if let (Some(start), Some(end)) = (on, end)
        && end > start
    {
        spans.push((start, end));
    }
    Folded { runs, spans }
}
/// How hard a contract is by the last words of its name in the game files,
/// such as "Hard" in "Adagio_Nyx_Lawful_Salvage_Hard" or "VE" for very easy.
fn tier(name: &str) -> Option<&'static str> {
    name.rsplit('_').take(3).find_map(|word| {
        Some(match word {
            "Intro" => "Intro",
            "VeryEasy" | "VE" => "Very easy",
            "Easy" | "E" => "Easy",
            "Medium" | "M" => "Medium",
            "Hard" | "H" => "Hard",
            "VeryHard" | "VH" => "Very hard",
            "Super" | "S" => "Super",
            "VLRT" => "VLRT",
            "LRT" => "LRT",
            "MRT" => "MRT",
            "HRT" => "HRT",
            "VHRT" => "VHRT",
            "ERT" => "ERT",
            _ => return None,
        })
    })
}
fn median(sorted: &[i64]) -> Option<i64> {
    let n = sorted.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(sorted[n / 2]),
        _ => Some((sorted[n / 2 - 1] + sorted[n / 2]) / 2),
    }
}
/// "300" in the mark "300 Rep" or "300 Rep (Contractor)" of a title.
fn rep(tags: &[String]) -> Option<i64> {
    tags.iter().find_map(|t| {
        let (n, rest) = t.split_once(' ')?;
        rest.starts_with("Rep").then(|| n.parse().ok()).flatten()
    })
}
/// What several titles of one kind of contract share, such as "Claim #".
fn shared(titles: &BTreeSet<&str>) -> String {
    let mut all = titles.iter();
    let Some(first) = all.next() else {
        return String::new();
    };
    let mut len = first.len();
    for t in all {
        len = len.min(first.bytes().zip(t.bytes()).take_while(|(a, b)| a == b).count());
    }
    while !first.is_char_boundary(len) {
        len -= 1;
    }
    // A number that differs is cut whole, not in the middle.
    let head = first[..len].trim_end_matches(|c: char| c.is_ascii_digit());
    if head.trim().chars().count() >= 4 {
        format!("{}…", head.trim_end())
    } else {
        format!("{first} and alike")
    }
}
/// Two steps this close together began as one.
const AT_ONCE: i64 = 1_500;
/// The words several steps begin with, such as "Board…".
fn common(texts: &BTreeSet<&str>) -> String {
    let mut all = texts.iter();
    let Some(first) = all.next() else { return String::new() };
    let words: Vec<&str> = first.split(' ').collect();
    let same = all.fold(words.len(), |n, t| {
        n.min(words.iter().zip(t.split(' ')).take_while(|(a, b)| a.eq_ignore_ascii_case(b)).count())
    });
    if same == words.len() { (*first).into() } else { format!("{}…", words[..same.max(1)].join(" ")) }
}
/// Steps with the same first word are one, since the rest names a ship or a
/// place that differs each time.
fn verb(text: &str) -> String {
    let word = text.split([' ', ':']).next().unwrap_or_default().to_lowercase();
    if word == "goto" { "go".into() } else { word }
}
/// How long each step of one finished run took. Going back to a step adds to it.
fn parts(run: &Run) -> Vec<(String, &str, i64)> {
    let Some((end, _)) = run.end else { return vec![] };
    let mut starts: Vec<(i64, &str)> = vec![];
    for (at, text) in run.steps.iter().filter(|(_, t)| !t.starts_with("OPTIONAL")) {
        if starts.last().is_none_or(|(was, _)| at - was > AT_ONCE) {
            starts.push((*at, text));
        }
    }
    match starts.first_mut() {
        None => return vec![],
        Some(first) if first.0 - run.start <= 5_000 => first.0 = run.start,
        // Accepted from afar, the first step often comes with the arrival.
        Some(_) => starts.insert(0, (run.start, "")),
    }
    let mut out: Vec<(String, &str, i64)> = vec![];
    for (i, (at, text)) in starts.iter().enumerate() {
        let time = starts.get(i + 1).map_or(end, |s| s.0).min(end) - at;
        let key = verb(text);
        match out.iter_mut().find(|p| p.0 == key) {
            Some(p) => p.2 += time,
            None => out.push((key, text, time)),
        }
    }
    out
}
/// Where the time of one kind of contract goes, in the order of the steps.
fn steps(runs: &[&Run]) -> Vec<Value> {
    // A run with a logout in it has no true time for the step it fell into.
    let whole: Vec<Vec<(String, &str, i64)>> =
        runs.iter().filter(|r| r.took().is_some() && r.away == 0).map(|r| parts(r)).filter(|p| !p.is_empty()).collect();
    let mut all: BTreeMap<&str, (Vec<i64>, usize, BTreeSet<&str>)> = BTreeMap::new();
    for run in &whole {
        for (i, (key, text, time)) in run.iter().enumerate() {
            let s = all.entry(key).or_default();
            s.0.push(*time);
            s.1 += i;
            s.2.insert(text);
        }
    }
    if all.len() < 2 {
        return vec![];
    }
    // A step hardly any run had says little about the next one.
    let mut list: Vec<_> = all.into_values().filter(|s| s.0.len() * 10 >= whole.len()).collect();
    list.sort_by(|a, b| (a.1 * b.0.len()).cmp(&(b.1 * a.0.len())));
    list.into_iter()
        .map(|(mut times, _, texts)| {
            times.sort_unstable();
            json!({"name":common(&texts),"usual":median(&times),"n":times.len(),"of":whole.len()})
        })
        .collect()
}
/// What one kind of contract paid the last time. Its own runs know best. The
/// title is asked where none of them does.
fn pay(runs: &[&Run], paid: &BTreeMap<String, Value>) -> Option<Value> {
    let own = runs.iter().filter_map(|r| r.pay).max();
    let by_title = || {
        let titles: BTreeSet<&str> = runs.iter().map(|r| r.title.as_str()).collect();
        titles.iter().filter_map(|t| paid.get(*t)).max_by_key(|p| p["at"].as_i64()).cloned()
    };
    own.map(|(at, paid)| json!({"at":at,"paid":paid})).or_else(by_title)
}
/// Give each payout to the run it was for. `told` are those of the balance, by
/// the end of the contract. Several that ended together under one title count
/// only when they are the same contract in the game files.
fn settle(runs: &mut [Run], told: &[(i64, String, i64)], logged: &[past::Pay]) {
    for p in logged {
        for run in runs.iter_mut().filter(|r| p.ids.contains(&r.id)) {
            run.pay = Some((p.at, p.paid));
        }
    }
    for (at, title, paid) in told {
        let mut near: Vec<&mut Run> = runs
            .iter_mut()
            .filter(|r| r.title == *title && r.how() == Some(How::Done) && r.end.is_some_and(|(end, _)| (end - at).abs() <= 5_000))
            .collect();
        if near.windows(2).all(|w| w[0].kind == w[1].kind)
            && let Some(run) = near.iter_mut().find(|r| r.pay.is_none())
        {
            run.pay = Some((*at, *paid));
        }
    }
}
/// The runs of each kind of contract, by what a page calls it. The number of
/// the contract in the game files says what belongs together. A title only
/// joins what goes by one name there under several numbers, and stands in for
/// a contract whose number the log did not give.
fn groups<'a>(runs: &[&'a Run]) -> Vec<(String, Vec<&'a Run>)> {
    fn root(up: &mut [usize], mut n: usize) -> usize {
        while up[n] != n {
            up[n] = up[up[n]];
            n = up[n];
        }
        n
    }
    let mut up: Vec<usize> = (0..runs.len()).collect();
    let mut first: HashMap<(&str, String), usize> = HashMap::new();
    for (n, r) in runs.iter().enumerate() {
        let title = Some((r.title.as_str(), r.tags.join(" ")));
        let kind = r.kind.as_deref().map(|k| (k, "kind".to_owned()));
        for key in [title, kind].into_iter().flatten() {
            let other = *first.entry(key).or_insert(n);
            let (a, b) = (root(&mut up, n), root(&mut up, other));
            up[a.max(b)] = a.min(b);
        }
    }
    let mut out: BTreeMap<usize, Vec<&Run>> = BTreeMap::new();
    for (n, r) in runs.iter().enumerate() {
        out.entry(root(&mut up, n)).or_default().push(r);
    }
    out.into_values()
        .map(|list| {
            let titles: BTreeSet<&str> = list.iter().map(|r| r.title.as_str()).collect();
            (if titles.len() > 1 { shared(&titles) } else { list[0].title.clone() }, list)
        })
        .collect()
}
/// The numbers of one kind of contract.
struct Stats {
    done: usize,
    failed: usize,
    left: usize,
    /// Sorted times of the finished ones.
    times: Vec<i64>,
}
impl Stats {
    /// `held` are the ones still open that the player may yet finish.
    fn of(runs: &[&Run], held: impl Fn(&Run) -> bool) -> Self {
        let count = |how: How| runs.iter().filter(|r| r.how() == Some(how)).count();
        let mut times: Vec<i64> = runs.iter().filter_map(|r| r.took()).collect();
        times.sort_unstable();
        Self {
            done: count(How::Done),
            failed: count(How::Failed),
            // One that was never closed was lost at a logout or handed back unseen.
            left: runs.iter().filter(|r| !matches!(r.how(), Some(How::Done | How::Failed)) && !held(r)).count(),
            times,
        }
    }
}
/// How the mission goes that another one gets its goods from. Every run of that
/// title counts, whatever its marks, and the older ones when none is recent.
fn feed(from: &str, shown: &[&Run], all: &[&Run], paid: &BTreeMap<String, Value>) -> Value {
    let of = |runs: &[&Run]| -> Vec<Run> {
        let mine = groups(runs).into_iter().filter(|(label, _)| label == from);
        mine.flat_map(|(_, runs)| runs.into_iter().cloned().collect::<Vec<_>>()).collect()
    };
    let mut runs = of(shown);
    if runs.iter().all(|r| r.took().is_none()) {
        runs = of(all);
    }
    let runs: Vec<&Run> = runs.iter().collect();
    let stats = Stats::of(&runs, |_| false);
    let newest = runs.iter().max_by_key(|r| r.start);
    let pay = pay(&runs, paid);
    json!({"usual":median(&stats.times),"timed":stats.times.len(),"done":stats.done,"failed":stats.failed,
        "rep":newest.and_then(|r| rep(&r.tags)),"paid":pay})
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
                    self.last = std::str::from_utf8(&row[..26]).ok().and_then(stamp).unwrap_or(self.last);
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
    /// Missions whose number in the telemetry was looked at.
    numbered: BTreeSet<String>,
}
impl Inner {
    /// The telemetry gives the tracked contract's number too. It stands in where
    /// the log has none, and a trace notes whether the two agree.
    fn number(&mut self, frame: &Value) {
        let d = &frame["data"];
        let (Some(kind), Some(title)) = (d["contractId"].as_str(), d["mission"].as_str()) else { return };
        let title = contracts::title(title).0;
        let events = &self.live.reader.events;
        let mut held: Vec<&str> = vec![];
        for e in events {
            match e {
                Ev::Took { id, title: t, .. } if *t == title && !held.contains(&id.as_str()) => held.push(id),
                Ev::Closed { id, .. } => held.retain(|h| h != id),
                _ => {}
            }
        }
        // Two of one name cannot be told apart.
        let [id] = held[..] else { return };
        if !self.numbered.insert(id.to_owned()) {
            return;
        }
        let logged = events.iter().find_map(|e| match e {
            Ev::Kind { id: i, kind, .. } if i == id => Some(kind.clone()),
            _ => None,
        });
        let says = match &logged {
            Some(k) if k.eq_ignore_ascii_case(kind) => "same",
            Some(_) => "different",
            None => "only in the telemetry",
        };
        if frame["mock"] != true {
            crate::feed::note(".local/contract-trace.txt", &format!("contract number {kind}: {says}"));
        }
        if logged.is_none() {
            let id = id.to_owned();
            self.live.reader.events.push(Ev::Kind { at: earnings::now(), id, kind: kind.into(), name: String::new() });
        }
    }
}
pub struct Runs {
    /// Without one, as in the simulator, nothing is kept.
    path: Option<String>,
    inner: Mutex<Inner>,
    told: pickup::Told,
}
impl Runs {
    pub fn open(mock: bool) -> Self {
        if mock {
            // The sample ends a few minutes ago, so one contract is on the clock.
            let mut reader = Reader::default();
            SAMPLE.lines().for_each(|row| reader.observe(row));
            let last = reader.events.iter().map(Ev::at).max().unwrap_or(0);
            let shift = earnings::now() - 250_000 - last;
            let events = reader.events.into_iter().map(|e| moved(e, shift)).collect();
            let saved = Saved { reading: READING, logs: BTreeMap::from([("sample".into(), events)]) };
            return Self { path: None, inner: Mutex::new(Inner { saved, ..Default::default() }), told: pickup::Told::open(true) };
        }
        Self::at(".local/runs-live.json")
    }
    /// The file only saves reading old logs again, so a damaged one is dropped.
    fn at(path: &str) -> Self {
        let saved = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .filter(|s| s.reading == READING)
            .unwrap_or_default();
        Self { path: Some(path.into()), inner: Mutex::new(Inner { saved, ..Default::default() }), told: pickup::Told::open(false) }
    }
    #[cfg(test)]
    pub(crate) fn local(dir: &Path) -> Self {
        let _ = fs::remove_file(".tools/runs-local.json");
        let runs = Self { path: Some(".tools/runs-local.json".into()), inner: Default::default(), told: pickup::Told::at(None) };
        runs.backups(dir);
        while runs.inner.lock().unwrap().left > 0 {
            runs.backups(dir);
        }
        runs
    }
    /// `frame` is what the displays show now, for the place of a new contract.
    fn live(&self, log: &Path, frame: &Value) {
        let mut inner = self.inner.lock().unwrap();
        if let Err(e) = inner.live.follow(log)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error=%e, "Contract runs: the game log could not be read");
        }
        inner.number(frame);
        self.told.note(&inner.live.reader.events, frame, earnings::now());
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
                let at = e.metadata().ok()?.modified().ok()?;
                (fresh && at.elapsed().is_ok_and(|age| age < REACH)).then_some((at, name))
            })
            .collect();
        new.sort();
        new.reverse();
        let total = new.len();
        let mut read_now = vec![];
        for (_, name) in new.into_iter().take(BATCH) {
            match read(&dir.join(&name)) {
                Ok(events) => read_now.push((name, events)),
                Err(e) => tracing::warn!(error=%e, "Contract runs: an old log could not be read"),
            }
        }
        let mut inner = self.inner.lock().unwrap();
        inner.left = total.saturating_sub(BATCH);
        if read_now.is_empty() {
            return;
        }
        inner.saved.reading = READING;
        inner.saved.logs.extend(read_now);
        if let Some(path) = &self.path
            && let Ok(text) = serde_json::to_vec(&inner.saved)
        {
            if let Err(e) = crate::store::put(path, text) {
                tracing::warn!(error=%e, "Contract runs not saved");
            }
        }
    }
    /// How many lines that is, which changes whenever there is news.
    pub(crate) fn size(&self) -> usize {
        let inner = self.inner.lock().unwrap();
        inner.saved.logs.values().map(Vec::len).sum::<usize>() + inner.live.reader.events.len()
    }
    /// Everything the logs said, oldest first, and how many are still to read.
    pub(crate) fn events(&self) -> (Vec<Ev>, usize) {
        let inner = self.inner.lock().unwrap();
        let mut events: Vec<Ev> = inner.saved.logs.values().flatten().cloned().collect();
        events.extend(inner.live.reader.events.iter().cloned());
        events.sort_by_key(Ev::at);
        (events, inner.left)
    }
    fn folded(&self, told_pay: &[(i64, String, i64)], paid: &mut BTreeMap<String, Value>) -> (Folded, usize) {
        let (events, _) = self.events();
        let logged = past::pays(&events);
        // Titles the balance never saw paid still have what the log said.
        let had: BTreeSet<String> = paid.keys().cloned().collect();
        for p in &logged {
            if let Some(title) = p.title.as_ref().filter(|t| !had.contains(*t)) {
                paid.insert(title.clone(), json!({"at":p.at,"paid":p.paid}));
            }
        }
        let inner = self.inner.lock().unwrap();
        // The simulator's sample is one session that still goes on.
        let end = if self.path.is_none() { Some(earnings::now()) } else { Some(inner.live.last).filter(|at| *at > 0) };
        let told = self.told.all();
        let mut folded = fold(events, end, &told);
        settle(&mut folded.runs, told_pay, &logged);
        (folded, inner.left)
    }
    /// `held` are the titles of the contracts the game still shows as held, when
    /// that is known. `paid` is what a title paid the last time, and `pool` the
    /// blueprints a kind of contract can give. `links` are the missions that take
    /// goods from another one.
    fn view(
        &self,
        days: Option<i64>,
        now: i64,
        held: Option<&BTreeSet<String>>,
        paid: &BTreeMap<String, Value>,
        payouts: &[(i64, String, i64)],
        links: &BTreeMap<String, links::Link>,
        pool: impl Fn(&str) -> Value,
    ) -> Value {
        let paid = &mut paid.clone();
        let (folded, left) = self.folded(payouts, paid);
        let paid = &*paid;
        let last = folded.spans.last().copied();
        // Play sessions, as stretches on a server with no long break between.
        let mut session: Option<(i64, i64, i64)> = None;
        for &(from, to) in folded.spans.iter().rev() {
            match &mut session {
                None => session = Some((from, to, to - from)),
                Some((start, _, played)) if *start - to < BREAK => {
                    *start = from;
                    *played += to - from;
                }
                Some(_) => break,
            }
        }
        let playing = last.is_some_and(|(_, to)| now - to < 120_000);
        // Still to be finished: taken or announced in this stretch of play.
        let open = |r: &Run| {
            r.end.is_none()
                && playing
                && last.is_some_and(|(from, _)| r.seen >= from - 60_000)
                && held.is_none_or(|h| h.contains(&r.title))
        };
        let since = days.map_or(i64::MIN, |d| now - d * 86_400_000);
        let all: Vec<&Run> = folded.runs.iter().collect();
        let shown: Vec<&Run> = folded.runs.iter().filter(|r| r.start >= since).collect();
        // The usual time of a kind comes from every run of it, whatever is shown.
        let usual: Vec<(String, Vec<&Run>)> = groups(&all);
        let like = |run: &Run| usual.iter().find(|(_, runs)| runs.iter().any(|r| std::ptr::eq(*r, run)));
        let clock: Vec<Value> = folded
            .runs
            .iter()
            .filter(|r| open(r))
            .map(|r| {
                // The same contract by its number, once it was done a few times.
                // Before that, all that go by its name.
                let alike = like(r).map(|(_, runs)| {
                    let same: Vec<&Run> = runs.iter().filter(|o| r.kind.is_some() && o.kind == r.kind).copied().collect();
                    if same.iter().filter(|o| o.took().is_some()).count() >= 3 { same } else { runs.clone() }
                });
                let stats = alike.as_ref().map(|runs| Stats::of(runs, open));
                let step = r.steps.iter().rev().find(|(_, t)| !t.starts_with("OPTIONAL")).map(|(at, text)| {
                    let key = verb(text);
                    let runs = alike.iter().flatten().filter(|o| o.took().is_some() && o.away == 0);
                    let mut times: Vec<i64> = runs.flat_map(|o| parts(o)).filter(|p| p.0 == key).map(|p| p.2).collect();
                    times.sort_unstable();
                    json!({"name":text,"since":at,"usual":median(&times)})
                });
                let times = stats.as_ref().map_or(&[][..], |s| &s.times);
                json!({"title":r.title,"tags":r.tags,"since":r.start + r.away,"place":r.place,"step":step,
                    "usual":median(times),"best":times.first(),"slow":times.last(),"n":times.len()})
            })
            .collect();
        let mut kinds: Vec<(i64, Value)> = groups(&shown)
            .into_iter()
            .map(|(label, runs)| {
                let stats = Stats::of(&runs, open);
                let newest = runs.iter().max_by_key(|r| r.start).expect("a group has a run");
                let gave: Vec<&&Run> = runs.iter().filter(|r| !r.prints.is_empty()).collect();
                let finished: Vec<&&Run> = runs.iter().filter(|r| r.how() == Some(How::Done)).collect();
                let dry = finished.iter().rev().take_while(|r| r.prints.is_empty()).count();
                let names: BTreeSet<&str> = runs.iter().flat_map(|r| r.prints.iter().map(String::as_str)).collect();
                // The lists of all contracts in the files that go by this name.
                let mut have: BTreeMap<String, bool> = BTreeMap::new();
                let mut known = false;
                let ids: BTreeSet<&str> = runs.iter().filter_map(|r| r.kind.as_deref()).collect();
                for id in ids {
                    let list = pool(id);
                    known |= list["items"].is_array();
                    for item in list["items"].as_array().into_iter().flatten() {
                        if let Some(name) = item["name"].as_str() {
                            *have.entry(name.into()).or_default() |= item["have"] == true;
                        }
                    }
                }
                let pool = known.then(|| {
                    json!({"of":have.len(),"have":have.values().filter(|h| **h).count(),
                        "missing":have.iter().filter(|(_, h)| !**h).map(|(n, _)| n).collect::<Vec<_>>()})
                });
                let recent: Vec<Value> = runs
                    .iter()
                    .rev()
                    .take(8)
                    .map(|r| {
                        json!({"at":r.start,"took":r.took(),"prints":r.prints,"place":r.place,
                            "how":r.how().map_or_else(|| json!(if open(r) { "open" } else { "lost" }), |h| json!(h))})
                    })
                    .collect();
                let trail: Vec<i64> = runs.iter().rev().filter_map(|r| r.took()).take(12).collect();
                // Bounties and claims of one name differ only in how hard they are.
                let mut tags = newest.tags.clone();
                let tiers: BTreeSet<&str> = runs.iter().filter_map(|r| r.tier).collect();
                if label != newest.title && tiers.len() == 1 {
                    tags.extend(tiers.iter().map(|t| (*t).to_owned()));
                }
                let link = links.get(&label).map(|l| {
                    json!({"from":l.from,"gives":l.gives,"needs":l.needs,"feed":feed(&l.from, &shown, &all, paid)})
                });
                let takes = handins::takes(&label).map(|(name, n)| json!({"name":name,"n":n}));
                (
                    newest.start,
                    json!({"title":label,"tags":tags,"rep":rep(&newest.tags),
                        "ids":runs.iter().filter_map(|r| r.kind.as_deref()).collect::<BTreeSet<_>>(),
                        "blueprint":newest.tags.iter().any(|t| t.starts_with("Blueprint")),
                        "n":runs.len(),"done":stats.done,"failed":stats.failed,"left":stats.left,
                        "usual":median(&stats.times),"best":stats.times.first(),"slow":stats.times.last(),
                        "timed":stats.times.len(),"times":trail,"last":newest.start,
                        "pickup":pickup::tally(runs.iter().map(|r| r.place.as_ref())),
                        "prints":{"runs":gave.len(),"names":names,"dry":dry},
                        "pool":pool,"paid":pay(&runs, paid),"recent":recent,"steps":steps(&runs),
                        "link":link,"takes":takes}),
                )
            })
            .collect();
        kinds.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let session = session.map(|(from, to, played)| {
            let mine: Vec<&Run> = folded.runs.iter().filter(|r| r.end.is_some_and(|(at, _)| (from..=to + 60_000).contains(&at))).collect();
            let done: Vec<&&Run> = mine.iter().filter(|r| r.how() == Some(How::Done)).collect();
            let pay: Vec<i64> = done.iter().filter_map(|r| r.pay.map(|p| p.1).or_else(|| paid.get(&r.title)?["paid"].as_i64())).collect();
            json!({"from":from,"to":to,"live":playing,"played":played,
                "done":done.len(),"failed":mine.iter().filter(|r| r.how() == Some(How::Failed)).count(),
                "rep":done.iter().filter_map(|r| rep(&r.tags)).sum::<i64>(),
                "prints":done.iter().flat_map(|r| r.prints.iter()).collect::<Vec<_>>(),
                // What each title paid the last time, so a sum of those.
                "paid":(!pay.is_empty()).then(|| pay.iter().sum::<i64>()),"priced":pay.len(),
                "busy":done.iter().filter_map(|r| r.took()).sum::<i64>()})
        });
        // Every mission by name, to pick one that gives the goods.
        let titles: BTreeSet<&str> = usual.iter().map(|(label, _)| label.as_str()).collect();
        json!({"titles":titles,"kinds":kinds.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),"clock":clock,
            "session":session,"left":left,"days":days,
            "first":folded.runs.first().map(|r| r.start)})
    }
}
/// Pay follows the rule of the earnings report: a display without the control
/// role gets the runs without what they paid.
fn unpaid(view: &mut Value) {
    for kind in view.get_mut("kinds").and_then(Value::as_array_mut).into_iter().flatten() {
        let Some(kind) = kind.as_object_mut() else { continue };
        kind.insert("paid".into(), Value::Null);
        if let Some(feed) = kind.get_mut("link").and_then(|l| l.get_mut("feed")).and_then(Value::as_object_mut) {
            feed.insert("paid".into(), Value::Null);
        }
    }
    if let Some(session) = view.get_mut("session").and_then(Value::as_object_mut) {
        session.insert("paid".into(), Value::Null);
        session.insert("priced".into(), 0.into());
    }
}
fn moved(e: Ev, by: i64) -> Ev {
    match e {
        Ev::Took { at, id, title, tags } => Ev::Took { at: at + by, id, title, tags },
        Ev::Kind { at, id, kind, name } => Ev::Kind { at: at + by, id, kind, name },
        Ev::Closed { at, id, how } => Ev::Closed { at: at + by, id, how },
        Ev::Print { at, name } => Ev::Print { at: at + by, name },
        Ev::On { at } => Ev::On { at: at + by },
        Ev::Off { at } => Ev::Off { at: at + by },
        Ev::Spot { at, spot, inside } => Ev::Spot { at: at + by, spot, inside },
        Ev::Law { at, system } => Ev::Law { at: at + by, system },
        Ev::Moved { at } => Ev::Moved { at: at + by },
        Ev::Set { at } => Ev::Set { at: at + by },
        Ev::Dead { at } => Ev::Dead { at: at + by },
        Ev::Step { at, id, text } => Ev::Step { at: at + by, id, text },
        Ev::Paid { at, paid, n } => Ev::Paid { at: at + by, paid, n },
        Ev::Sold { at, name, scu, paid, shop } => Ev::Sold { at: at + by, name, scu, paid, shop },
        Ev::Refused { at } => Ev::Refused { at: at + by },
        Ev::Level { at, fps, secs } => Ev::Level { at: at + by, fps, secs },
        Ev::Build { at, name } => Ev::Build { at: at + by, name },
        Ev::Stock { at, shop, goods } => Ev::Stock { at: at + by, shop, goods },
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    /// Only runs this recent. All of them when not given.
    days: Option<i64>,
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<links::Edit>,
) -> Result<StatusCode, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    app.links.edit(edit)?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(ask): Query<Ask>,
) -> Result<Response, StatusCode> {
    if ask.days.is_some_and(|d| !(1..=3650).contains(&d)) {
        return Err(StatusCode::BAD_REQUEST);
    }
    // The contracts list knows which ones a logout took, and what the player said.
    let held: Option<BTreeSet<String>> = (!app.feed.simulated).then(|| {
        let board = app.contracts.view();
        let rows = board["active"].as_array().into_iter().flatten();
        rows.filter(|c| c["doubt"] != true).filter_map(|c| c["title"].as_str().map(str::to_owned)).collect()
    });
    let now = earnings::now();
    let (paid, payouts) = (app.feed.earnings.paid(), app.feed.earnings.payouts());
    let mut view = app.runs.view(ask.days, now, held.as_ref(), &paid, &payouts, &app.links.all(), |kind| app.blueprints.gives(Some(kind)));
    // Whether each is still offered at the player's rank.
    let points = crate::ranks::plain(&handins::ranks(&app));
    for kind in view["kinds"].as_array_mut().into_iter().flatten() {
        let ids = kind["ids"].take();
        kind["closed"] = crate::ranks::verdict(ids.as_array().into_iter().flatten().filter_map(Value::as_str), &points, true).into();
    }
    if !access.control {
        unpaid(&mut view);
    }
    view["control"] = access.control.into();
    // The session grows with every line of the log. A minute of it is news, a second is not.
    let mut coarse = view.clone();
    for key in ["to", "played"] {
        if let Some(ms) = coarse["session"][key].as_i64() {
            coarse["session"][key] = (ms / 60_000).into();
        }
    }
    let mark = crate::fixed::mark(&coarse);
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
        for turn in 0u32.. {
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let log = &game::log();
                let frame = state.feed.display.borrow().clone();
                state.runs.live(log, &frame);
                // Old logs a batch at a time until all are read, then a look once a minute.
                if state.runs.inner.lock().unwrap().left > 0 || turn.is_multiple_of(20) {
                    state.runs.backups(&log.with_file_name("logbackups"));
                }
            })
            .await;
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Vec<Ev> {
        let mut reader = Reader::default();
        SAMPLE.lines().for_each(|row| reader.observe(row));
        reader.events
    }
    fn none(_: &str) -> Value {
        Value::Null
    }
    fn kind<'a>(view: &'a Value, title: &str) -> &'a Value {
        view["kinds"].as_array().unwrap().iter().find(|k| k["title"] == title).unwrap_or(&Value::Null)
    }
    #[test]
    fn the_sample_adds_up() {
        // Without what the log says of pay, which has tests of its own.
        let events: Vec<Ev> = sample().into_iter().filter(|e| !matches!(e, Ev::Paid { .. })).collect();
        let end = events.iter().map(Ev::at).max().unwrap();
        let runs = Runs { path: None, inner: Mutex::new(Inner { saved: Saved { reading: READING, logs: BTreeMap::from([("a".into(), events)]) }, ..Default::default() }), told: pickup::Told::at(None) };
        let paid = BTreeMap::from([("Retake Boarded Vessel".to_owned(), json!({"at":1,"paid":52_000}))]);
        let pool = |_: &str| json!({"items":[{"name":"Lightstrike I Cannon","have":true},{"name":"Testudo Legs","have":false}]});
        let links = BTreeMap::from([(
            "Claim #…".to_owned(),
            links::Link { from: "Retake Boarded Vessel".into(), gives: 3, needs: 5 },
        )]);
        // Seen from five seconds after its last line, as the simulator shows it.
        let now = earnings::now();
        let shift = now - 5_000 - end;
        let view = {
            let mut inner = runs.inner.lock().unwrap();
            let moved_all: Vec<Ev> = inner.saved.logs.remove("a").unwrap().into_iter().map(|e| moved(e, shift)).collect();
            inner.saved.logs.insert("a".into(), moved_all);
            drop(inner);
            runs.view(None, now, None, &paid, &[], &links, pool)
        };
        let retake = kind(&view, "Retake Boarded Vessel");
        assert_eq!((retake["n"].as_i64(), retake["done"].as_i64(), retake["failed"].as_i64()), (Some(5), Some(4), Some(1)), "{retake}");
        assert_eq!(retake["rep"], 300);
        // 9:30, 12:10, 11:00 and 8:20. The second sat through five minutes off the server.
        assert_eq!(retake["usual"], 615_000);
        assert_eq!(retake["best"], 500_000);
        assert_eq!(retake["paid"]["paid"], 52_000);
        assert_eq!(retake["steps"][1], json!({"name":"Board The…","usual":240_000,"n":2,"of":2}), "{}", retake["steps"]);
        assert_eq!(view["clock"][0]["step"]["name"], "Reach the ship in distress");
        // Levski, open space, a gateway, Levski twice.
        assert_eq!(retake["pickup"]["places"][0], json!({"name":"Levski","body":null,"system":"Nyx","n":3}), "{}", retake["pickup"]);
        assert_eq!(retake["pickup"]["unknown"], 0);
        assert_eq!(retake["recent"][2]["place"], json!({"how":"in","name":"Stanton Gateway","body":null,"system":"Nyx"}));
        assert_eq!(view["clock"][0]["place"]["name"], "Levski");
        let distress = kind(&view, "Ship In Distress");
        assert_eq!(distress["blueprint"], true);
        assert_eq!(distress["done"], 3);
        assert_eq!(distress["prints"]["runs"], 1);
        assert_eq!(distress["prints"]["dry"], 1);
        assert_eq!(distress["prints"]["names"], json!(["Marlin"]));
        assert_eq!(distress["pool"], json!({"of":2,"have":1,"missing":["Testudo Legs"]}));
        // The fourth one is still held, and is neither lost nor counted as done.
        assert_eq!((distress["n"].as_i64(), distress["left"].as_i64()), (Some(4), Some(0)));
        assert_eq!(view["clock"].as_array().unwrap().len(), 1, "{}", view["clock"]);
        assert_eq!(view["clock"][0]["title"], "Ship In Distress");
        assert_eq!(view["clock"][0]["n"], 3);
        // Two bounties with their own numbers are one kind of contract.
        let claim = kind(&view, "Claim #…");
        assert_eq!(claim["done"], 2, "{}", view["kinds"]);
        // It takes goods from the other one, whose runs come with it.
        let feed = json!({"usual":615_000,"timed":4,"done":4,"failed":1,"rep":300,"paid":{"at":1,"paid":52_000}});
        assert_eq!(claim["link"], json!({"from":"Retake Boarded Vessel","gives":3,"needs":5,"feed":feed}));
        assert_eq!(retake["link"], Value::Null);
        assert_eq!(view["titles"], json!(["Claim #…", "Retake Boarded Vessel", "Ship In Distress"]));
        let session = &view["session"];
        assert_eq!(session["live"], true);
        assert_eq!(session["done"], 9);
        assert_eq!(session["rep"], 4 * 300 + 3 * 300);
        assert_eq!(session["paid"], 4 * 52_000);
        // A display without the control role gets all of it but the pay.
        let mut plain = view.clone();
        unpaid(&mut plain);
        assert!(!plain.to_string().contains("52000") && !plain.to_string().contains("208000"), "{plain}");
        assert_eq!(kind(&plain, "Retake Boarded Vessel")["usual"], 615_000);
        assert_eq!(kind(&plain, "Retake Boarded Vessel")["link"], Value::Null);
        assert_eq!(kind(&plain, "Claim #…")["link"]["feed"]["paid"], Value::Null);
        assert_eq!((plain["session"]["done"].as_i64(), plain["session"]["paid"].as_i64()), (Some(9), None));
        // A contract the game no longer shows as held is not on the clock.
        let held = BTreeSet::new();
        let view = runs.view(None, now, Some(&held), &paid, &[], &links, none);
        assert_eq!(view["clock"], json!([]));
        assert_eq!(kind(&view, "Ship In Distress")["left"], 1);
        // Seen a day later the session is over, and the open one counts as lost.
        let view = runs.view(Some(30), now + 86_400_000, None, &paid, &[], &links, none);
        assert_eq!(view["session"]["live"], false);
        assert_eq!(view["clock"], json!([]));
        assert_eq!(kind(&view, "Ship In Distress")["left"], 1);
        assert_eq!(runs.view(Some(1), now + 3 * 86_400_000, None, &paid, &[], &links, none)["kinds"], json!([]));
    }
    #[test]
    fn contracts_go_by_their_number() {
        let run = |id: &str, title: &str, tag: &str, kind: &str, at: i64| {
            let took = Ev::Took { at, id: id.into(), title: title.into(), tags: if tag.is_empty() { vec![] } else { vec![tag.into()] } };
            let kind = (!kind.is_empty()).then(|| Ev::Kind { at, id: id.into(), kind: kind.into(), name: String::new() });
            [Some(took), kind, Some(Ev::Closed { at: at + 60_000, id: id.into(), how: How::Done })].into_iter().flatten()
        };
        let mut events: Vec<Ev> = vec![];
        // One contract whose marks changed, one of the same name and another
        // number, one without a number, and another contract.
        events.extend(run("a", "Distress", "", "k1", 0));
        events.extend(run("b", "Distress", "300 Rep", "k1", 100_000));
        events.extend(run("c", "Distress", "300 Rep", "k2", 200_000));
        events.extend(run("d", "Distress", "300 Rep", "", 300_000));
        events.extend(run("e", "Haul", "", "k3", 400_000));
        // Two of one title and two numbers that end together.
        events.extend(run("f", "Hunt", "", "k4", 500_000));
        events.extend(run("g", "Hunt", "", "k5", 500_000));
        let mut folded = fold(events, None, &Default::default());
        let told = [(160_100, "Distress".to_owned(), 7_000), (360_000, "Distress".to_owned(), 5_000), (560_000, "Hunt".to_owned(), 9_000)];
        let logged = [past::Pay { at: 60_000, paid: 6_000, title: None, ids: vec!["a".into()] }];
        settle(&mut folded.runs, &told, &logged);
        let pays: Vec<_> = folded.runs.iter().map(|r| r.pay.map(|p| p.1)).collect();
        assert_eq!(pays, [Some(6_000), Some(7_000), None, Some(5_000), None, None, None]);
        let all: Vec<&Run> = folded.runs.iter().collect();
        let groups = groups(&all);
        let sizes: Vec<_> = groups.iter().map(|(name, runs)| (name.as_str(), runs.len())).collect();
        assert_eq!(sizes, [("Distress", 4), ("Haul", 1), ("Hunt", 2)]);
        let by_title = BTreeMap::from([("Haul".to_owned(), json!({"at":1,"paid":3}))]);
        assert_eq!(pay(&groups[0].1, &by_title), Some(json!({"at":360_000,"paid":5_000})));
        assert_eq!(pay(&groups[1].1, &by_title), Some(json!({"at":1,"paid":3})));
        assert_eq!(pay(&groups[2].1, &by_title), None);
    }
    #[test]
    fn where_the_time_goes() {
        let mut events = vec![];
        let mut run = |id: &str, at: i64, steps: &[(i64, &str)], end: i64| {
            events.push(Ev::Took { at, id: id.into(), title: "Retake".into(), tags: vec![] });
            events.extend(steps.iter().map(|(t, s)| Ev::Step { at: at + t * 1000, id: id.into(), text: (*s).into() }));
            events.push(Ev::Closed { at: at + end * 1000, id: id.into(), how: How::Done });
        };
        run("a", 0, &[(0, "Go To Ship"), (100, "Board The Drake Corsair"), (101, "Hide"), (300, "Go To Ship"), (320, "Repair")], 400);
        // The first step came late here, and one step was optional.
        run("b", 1_000_000, &[(50, "Goto Ship"), (90, "OPTIONAL: Look"), (150, "Board The RSI Zeus")], 250);
        // Nothing but a start says nothing about steps.
        run("c", 2_000_000, &[], 100);
        let folded = fold(events, None, &Default::default());
        let runs: Vec<&Run> = folded.runs.iter().collect();
        assert_eq!(json!(steps(&runs)), json!([
            {"name":"","usual":50_000,"n":1,"of":2},
            {"name":"Go…","usual":110_000,"n":2,"of":2},
            {"name":"Board The…","usual":150_000,"n":2,"of":2},
            {"name":"Repair","usual":80_000,"n":1,"of":2},
        ]));
        assert!(steps(&runs[2..]).is_empty());
    }
    #[test]
    fn the_telemetry_stands_in_for_a_number() {
        let took = |id: &str, title: &str| Ev::Took { at: 1, id: id.into(), title: title.into(), tags: vec![] };
        let mut inner = Inner::default();
        inner.live.reader.events = vec![took("a", "Haul"), took("b", "Hunt"), took("c", "Hunt")];
        let frame = |title: &str| json!({"mock":true,"data":{"mission":title,"contractId":"k"}});
        inner.number(&frame("Hunt"));
        assert_eq!(inner.live.reader.events.len(), 3);
        inner.number(&frame("Haul"));
        inner.number(&frame("Haul"));
        assert_eq!(inner.live.reader.events.len(), 4);
        assert!(matches!(&inner.live.reader.events[3], Ev::Kind { id, kind, .. } if id == "a" && kind == "k"));
    }
    #[test]
    fn ends_and_breaks() {
        let took = |at, id: &str| Ev::Took { at, id: id.into(), title: "Haul".into(), tags: vec![] };
        let closed = |at, id: &str, how| Ev::Closed { at, id: id.into(), how };
        let folded = fold(
            vec![
                Ev::On { at: 0 },
                took(1_000, "a"),
                // The same end three times, and only one says how.
                closed(61_000, "a", How::Ended),
                closed(61_001, "a", How::Done),
                closed(61_002, "a", How::Failed),
                took(100_000, "b"),
                Ev::Off { at: 200_000 },
                Ev::On { at: 500_000 },
                took(520_000, "b"),
                closed(600_000, "b", How::Done),
                // Two finished at once, so the blueprint is nobody's.
                took(700_000, "c"),
                took(700_000, "d"),
                closed(800_000, "c", How::Done),
                closed(800_500, "d", How::Done),
                Ev::Print { at: 801_000, name: "Cannon".into() },
            ],
            Some(900_000),
            &BTreeMap::new(),
        );
        assert_eq!(folded.runs[0].end, Some((61_000, How::Done)));
        assert_eq!(folded.runs[0].took(), Some(60_000));
        assert_eq!(folded.runs[1].away, 300_000);
        assert_eq!(folded.runs[1].took(), Some(200_000));
        assert!(folded.runs.iter().all(|r| r.prints.is_empty()));
        assert_eq!(folded.spans, vec![(0, 200_000), (500_000, 900_000)]);
        assert_eq!(median(&[1, 2, 3, 10]), Some(2));
        assert_eq!(rep(&["Blueprint".into(), "300 Rep (Contractor)".into()]), Some(300));
        assert_eq!(shared(&BTreeSet::from(["Claim #89470", "Claim #83519"])), "Claim #…");
        assert_eq!(shared(&BTreeSet::from(["Alpha", "Beta"])), "Alpha and alike");
        assert_eq!(tier("Adaigo_Nyx_Lawful_Salvage_Hard"), Some("Hard"));
        assert_eq!(tier("HeadHunters_ShipAmbush_Nyx_VeryEasy_V"), Some("Very easy"));
        assert_eq!(tier("CB_MG_L_Eckhart_MultiKillHVT_E"), Some("Easy"));
        assert_eq!(tier("HH_Pyro_RegionB_Lagrange_VLRT_DefendShip"), Some("VLRT"));
        assert_eq!(tier("InterSec_BoardShip"), None);
    }
    /// Reads this PC's own logs when they are there, and prints the result.
    #[test]
    #[ignore]
    fn local_logs() {
        let dir = game::old_logs();
        let runs = Runs { path: None, inner: Default::default(), told: pickup::Told::at(None) };
        // `DOGLEG_COPY` is a folder with a copy of `.local`, for what was paid.
        let paid = std::env::var("DOGLEG_COPY").map_or_else(
            |_| BTreeMap::new(),
            |copy| {
                let home = std::env::current_dir().unwrap();
                std::env::set_current_dir(copy).unwrap();
                let paid = earnings::Ledger::open(false).paid();
                std::env::set_current_dir(home).unwrap();
                paid
            },
        );
        let began = std::time::Instant::now();
        for _ in 0..40 {
            runs.backups(&dir);
        }
        runs.live(&game::log(), &Value::Null);
        eprintln!("read in {:?}", began.elapsed());
        let view = runs.view(Some(30), earnings::now(), None, &paid, &[], &links::Links::open(true).all(), none);
        for k in view["kinds"].as_array().unwrap() {
            eprintln!(
                "{:>3} done {:>2} failed {:>2} left  usual {:>5.1} min  best {:>5.1}  prints {} dry {}  {} {}",
                k["done"], k["failed"], k["left"],
                k["usual"].as_f64().unwrap_or(0.) / 60_000., k["best"].as_f64().unwrap_or(0.) / 60_000.,
                k["prints"]["runs"], k["prints"]["dry"], k["title"], k["tags"]
            );
        }
        let (folded, _) = runs.folded(&[], &mut BTreeMap::new());
        let mut how: BTreeMap<String, usize> = BTreeMap::new();
        for r in &folded.runs {
            *how.entry(r.place.as_ref().map_or("unknown".into(), |p| format!("{:?}", p.how))).or_default() += 1;
        }
        eprintln!("pickups {how:?}");
        for r in folded.runs.iter().rev().take(60) {
            eprintln!("{} {:?} {}", time::OffsetDateTime::from_unix_timestamp(r.start / 1000).unwrap(), r.place, r.title);
        }
        if let Ok(copy) = std::env::var("DOGLEG_COPY") {
            fs::write(Path::new(&copy).join("runs.json"), view.to_string()).unwrap();
        }
        eprintln!("session {}", view["session"]);
        eprintln!("clock {}", view["clock"]);
    }
}
