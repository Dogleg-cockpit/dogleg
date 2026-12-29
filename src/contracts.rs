//! Accepted contracts, read from the game's own local log. The telemetry SDK
//! reports the tracked mission only. The log is opened for reading and nothing
//! here can reach the game.
use crate::{
    App,
    control::Access,
    drivers, game,
    earnings::{self, Event, Kind},
};
use axum::{Extension, Json, extract::State, http::StatusCode};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
    time::Duration,
};

const NOTICE: &str = " [Notice] <SHUDEvent_OnNotification> Added notification \"";
const SAMPLE: &str = include_str!("../examples/contracts/Game.log.txt");
/// How far back into an already running session the first read reaches.
const REACH: u64 = 128 * 1024 * 1024;
const CHUNK: u64 = 4 * 1024 * 1024;
/// The game announces a contract that survived a login again within a minute of
/// the connection, and at about the time the player spawns.
const SETTLE: i64 = 60_000;
const LOADING: i64 = 180_000;
/// A blueprint follows the contract that gave it within seconds. Over this PC's
/// 420 logs the longest was 7.
const REWARD: i64 = 15_000;
/// How long the player's own marks are kept.
const KEEP: i64 = 30 * 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Open,
    Done,
    Failed,
    Withdrawn,
    Expired,
    Abandoned,
    /// The game took the player off the contract when they left the server.
    Dropped,
    Ended,
}
#[derive(Clone, Serialize)]
struct Step {
    #[serde(skip)]
    id: String,
    text: String,
    state: Phase,
}
/// Why an open contract may be gone, though the log never ended it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gone {
    /// The game said so while the player was leaving the server.
    Dropped,
    /// It was not announced again after a new login. Likely, not certain.
    Unseen,
}
#[derive(Clone, Serialize)]
struct Contract {
    #[serde(skip)]
    id: String,
    title: String,
    tags: Vec<String>,
    since: String,
    steps: Vec<Step>,
    /// When the game last showed that this contract is held.
    #[serde(skip)]
    seen: i64,
    #[serde(skip)]
    gone: Option<(i64, Gone)>,
}
#[derive(Clone)]
struct Closed {
    id: String,
    title: String,
    state: Phase,
    at: String,
}
#[derive(Clone, Serialize)]
struct Note {
    text: String,
    at: String,
}
/// A received blueprint.
#[derive(Clone, Serialize, Deserialize)]
pub struct Got {
    pub name: String,
    pub at: String,
    /// The contract that gave it, blank when the log does not make it clear.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
}
/// Names the player's character at login.
const GEID: &str = "[Notice] <AccountLoginCharacterStatus_Character> ";
const WRECKED: &str = "[Notice] <Vehicle Destroyed> ";
/// Ends the line of a server that dropped a player who did nothing.
const KICK: &str = "player inactive";
#[derive(Clone, Default)]
pub struct Board {
    active: Vec<Contract>,
    recent: Vec<Closed>,
    blueprints: Vec<Got>,
    refinery: Vec<Note>,
    /// What can explain a change of the balance. Stays on the server.
    events: Vec<Event>,
    /// When the game removed the player for inactivity.
    kicks: Vec<i64>,
    tag: String,
    offset: u64,
    /// A notification whose text continues on the next line of the log.
    open: Option<(String, String, u8)>,
    /// The player's own id while they are off the server. Never sent.
    away: Option<String>,
    /// The player's own id in the game. Never sent.
    me: Option<String>,
    /// Mission id to the id of its contract in the game files. The game logs it
    /// a moment before it announces the contract.
    kinds: BTreeMap<String, String>,
    /// The last login, and when its contracts should all be announced.
    login: Option<(i64, i64)>,
}
/// What the player said about a contract the log left open.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Mark {
    at: i64,
    held: bool,
}
type Marks = BTreeMap<String, Mark>;
/// A name for a contract that a page can send back. The game's id stays here.
fn key(id: &str) -> String {
    let hash = digest(&SHA256, id.as_bytes());
    hash.as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The value between `key` and `end`.
fn field<'a>(row: &'a str, key: &str, end: char) -> Option<&'a str> {
    let (_, rest) = row.split_once(key)?;
    Some(rest.split_once(end)?.0)
}
fn stamp(row: &str) -> Option<&str> {
    let s = row.strip_prefix('<')?.split_once('>')?.0;
    (s.len() <= 32 && s.ends_with('Z') && s.is_ascii()).then_some(s)
}
/// Every blueprint one finished log announced, oldest first.
pub fn received(path: &Path) -> std::io::Result<Vec<Got>> {
    let mut file = BufReader::with_capacity(1 << 20, fs::File::open(path)?);
    let (mut row, mut list, mut board) = (vec![], vec![], Board::default());
    loop {
        row.clear();
        if file.read_until(b'\n', &mut row)? == 0 {
            return Ok(list);
        }
        // Few lines are about contracts. Look at the rest no further. A notice
        // can go on in the next line.
        if board.open.is_some()
            || row.get(26..).is_some_and(|r| {
                [
                    &b" [Notice] <SHUDEvent_On"[..],
                    b" [Notice] <MissionEnded>",
                    b" [Notice] <EndMission>",
                ]
                .iter()
                .any(|kind| r.starts_with(kind))
            })
        {
            board.observe(String::from_utf8_lossy(&row).trim_end());
            list.append(&mut board.blueprints);
        }
    }
}
/// Split the game's `<EM4>[BP]</EM4>` marks off a title.
pub(crate) fn title(raw: &str) -> (String, Vec<String>) {
    let (mut plain, mut tags, mut rest) = (String::new(), vec![], raw);
    while let Some((before, tail)) = rest.split_once('<') {
        let Some((name, after)) = tail.split_once('>') else {
            break;
        };
        plain.push_str(before);
        rest = after;
        if !name.starts_with('/')
            && let Some((inside, after)) = rest.split_once(&format!("</{name}>"))
        {
            match inside.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                Some("BP") => tags.push("Blueprint".to_owned()),
                Some("BP?") => tags.push("Blueprint?".to_owned()),
                Some(tag) => tags.push(short(tag, 40)),
                None => plain.push_str(inside),
            }
            rest = after;
        }
    }
    plain.push_str(rest);
    tags.truncate(6);
    (short(&plain, 160), tags)
}
fn short(s: &str, max: usize) -> String {
    let words = s.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().filter(|c| !c.is_control()).take(max).collect()
}
fn push<T>(list: &mut Vec<T>, item: T, max: usize) {
    list.insert(0, item);
    list.truncate(max);
}

impl Board {
    fn observe(&mut self, row: &str) {
        if let Some((at, mut text, lines)) = self.open.take() {
            let rest = row.split_once('>').map_or(row, |(_, rest)| rest);
            text.push(' ');
            text.push_str(rest);
            if text.contains("] to queue.") {
                self.notice(&at, &text);
                return;
            }
            // A line that is no continuation ends the wait.
            if lines < 3 && !row.contains(" [Notice] ") {
                self.open = Some((at, text, lines + 1));
                return;
            }
        }
        let Some(at) = stamp(row) else { return };
        self.session(at, row);
        if let Some(event) = earnings::trade(at, row).or_else(|| earnings::claim(at, row)) {
            self.events.push(event);
            return;
        }
        if let Some((prefix, text)) = row.split_once(NOTICE) {
            if prefix.len() != at.len() + 2 {
                return;
            }
            if text.contains("] to queue.") {
                self.notice(at, text);
            } else if text.starts_with("Objective ") || text.starts_with("Contract ") {
                self.open = Some((at.to_owned(), text.to_owned(), 0));
            }
        } else if row.contains("[Notice] <CLocalMissionPhaseMarker::CreateMarker> ") {
            if let (Some(id), Some(kind)) =
                (field(row, "missionId [", ']'), field(row, "contractDefinitionId[", ']'))
                && !self.kinds.contains_key(id)
            {
                self.kinds.insert(id.into(), kind.into());
            }
        } else if row.contains(GEID) {
            self.me = field(row, " geid ", ' ').map(str::to_owned);
        } else if row.contains(WRECKED) {
            self.wreck(at, row);
        } else if row.contains("[Notice] <ObjectiveUpserted> ") {
            let state = match field(row, "MISSION_OBJECTIVE_STATE_", ' ') {
                Some("INPROGRESS") => Phase::Open,
                Some("COMPLETED") => Phase::Done,
                Some("FAILED") => Phase::Failed,
                Some("WITHDRAWN") => Phase::Withdrawn,
                _ => return,
            };
            if let (Some(id), Some(step)) =
                (field(row, "mission_id ", ' '), field(row, "objective_id ", ' '))
                && let Some(s) = self
                    .active
                    .iter_mut()
                    .find(|c| c.id == id)
                    .and_then(|c| c.steps.iter_mut().find(|s| s.id == step))
            {
                s.state = state;
            }
        } else if row.contains("[Notice] <MissionEnded> ") {
            let state = match field(row, "mission_state MISSION_STATE_", ' ') {
                Some("COMPLETED") => Phase::Done,
                Some("FAILED") => Phase::Failed,
                Some("WITHDRAWN") => Phase::Withdrawn,
                Some("EXPIRED") => Phase::Expired,
                _ => Phase::Ended,
            };
            if let Some(id) = field(row, "mission_id ", ' ') {
                self.close(id, state, at);
            }
        } else if row.contains("[Notice] <EndMission> ") {
            let state = match field(row, "CompletionType[", ']') {
                Some("Complete") => Phase::Done,
                Some("Fail") => Phase::Failed,
                Some("Abandon") => Phase::Abandoned,
                _ => Phase::Ended,
            };
            if let Some(id) = field(row, "MissionId[", ']') {
                self.close(id, state, at);
            }
        }
    }
    /// A wreck counts when the player broke it up for salvage, not when it was
    /// shot or belongs to another crew.
    fn wreck(&mut self, at: &str, row: &str) {
        let class = field(row, " class '", '\'').and_then(|c| c.split_once("_Unmanned_Salvage"));
        let by = field(row, " killer '", ']').and_then(|k| k.rsplit_once('[')).map(|k| k.1);
        if let Some((class, _)) = class
            && row.contains(" reason [GameRules] ")
            && self.me.is_some()
            && by == self.me.as_deref()
        {
            self.event(at, Kind::Wreck, &short(class, 80));
        }
    }
    /// Leaving a server and coming back, and what that does to open contracts.
    fn session(&mut self, at: &str, row: &str) {
        if let Some((joined, due)) = self.login
            && let Some(now) = earnings::stamp(at)
            && now >= due
        {
            self.login = None;
            for c in self.active.iter_mut().filter(|c| c.seen < joined) {
                c.gone.get_or_insert((now, Gone::Unseen));
            }
        }
        if row.contains("[Notice] <Channel Disconnected> ") {
            // The game also closes its own menu's channel. That is no logout.
            if row.contains(" gamerules=\"SC_Default\" ") {
                if row.contains(KICK) {
                    self.kicks.extend(earnings::stamp(at));
                }
                self.away = field(row, " playerGEID=", ' ').map(str::to_owned);
                self.login = None;
            }
        } else if row.contains("[Notice] <Join PU> ") {
            self.away = None;
            self.login = earnings::stamp(at).map(|t| (t, t + LOADING));
        } else if row.contains("> [CSessionManager::OnClientSpawned] Spawned!") {
            if let (Some((_, due)), Some(now)) = (&mut self.login, earnings::stamp(at)) {
                *due = (*due).min(now + SETTLE);
            }
        } else if row.contains("[Notice] <PlayerLeft> ")
            // During play the same line also comes when a party member leaves,
            // and for contracts that are handed back a second later.
            && let Some(me) = &self.away
            && field(row, " - player_id ", ' ') == Some(me)
            && let Some(id) = field(row, "mission_id ", ' ')
            && let Some(now) = earnings::stamp(at)
            && let Some(c) = self.active.iter_mut().find(|c| c.id == id)
        {
            c.gone = Some((now, Gone::Dropped));
        }
    }
    /// The game shows that the player holds this contract.
    fn held(&mut self, id: &str, at: &str) -> bool {
        let Some(c) = self.active.iter_mut().find(|c| c.id == id) else {
            return false;
        };
        c.seen = earnings::stamp(at).unwrap_or(c.seen);
        c.gone = None;
        true
    }
    /// The board with the player's own marks applied. A later sign of life in
    /// the log wins over a mark, and so does a result the game reported.
    fn view(&self, marks: &Marks) -> Value {
        let mut active = vec![];
        let mut recent: Vec<(i64, Value)> = self
            .recent
            .iter()
            .map(|c| {
                let at = earnings::stamp(&c.at).unwrap_or_default();
                (at, json!({"title":c.title,"state":c.state,"at":at}))
            })
            .collect();
        for c in &self.active {
            let mark = marks.get(&c.id);
            let gone = c.gone.filter(|(at, _)| !mark.is_some_and(|m| m.held && m.at >= *at));
            let closed = match (mark, gone) {
                (Some(m), _) if !m.held && m.at >= c.seen => Some((m.at, Phase::Abandoned)),
                (_, Some((at, Gone::Dropped))) => Some((at, Phase::Dropped)),
                _ => None,
            };
            let key = key(&c.id);
            if let Some((at, state)) = closed {
                recent.push((at, json!({"title":c.title,"state":state,"at":at,"key":key})));
            } else {
                let mut row = json!(c);
                row["key"] = json!(key);
                row["doubt"] = json!(gone.is_some());
                row["kind"] = json!(self.kinds.get(&c.id));
                active.push(row);
            }
        }
        recent.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        // Everything that can be brought back stays in the list.
        let mut room = 8;
        let recent: Vec<Value> = recent
            .into_iter()
            .map(|(_, row)| row)
            .filter(|row| {
                let shown = room > 0 || row["key"].is_string();
                room -= i32::from(room > 0);
                shown
            })
            .collect();
        json!({"active":active,"recent":recent,"blueprints":self.blueprints,"refinery":self.refinery})
    }
    /// One notification the game queued. `text` starts at its first word.
    fn notice(&mut self, at: &str, text: &str) {
        // Titles can hold quotes and colons, so the end is the queue number.
        let Some((body, meta)) = text
            .split_once("] to queue.")
            .and_then(|(head, meta)| Some((head.rsplit_once("\" [")?.0, meta)))
        else {
            return;
        };
        let body = body.trim().trim_end_matches(':').trim();
        if let Some(place) = body
            .split_once(" been Completed at ")
            .filter(|(order, _)| order.contains("Refinery Work Order"))
        {
            // "Refinery Work Order has" or "2 Refinery Work Orders have".
            let count = place.0.split(' ').next().and_then(|n| n.parse::<u32>().ok());
            let text = short(&format!("{} at {}", count.unwrap_or(1), place.1), 100);
            self.event(at, Kind::Ready, &text);
            push(&mut self.refinery, Note { text, at: at.into() }, 6);
            return;
        }
        let Some((kind, body)) = body.split_once(": ") else {
            return;
        };
        if kind == "Received Blueprint" {
            let name = title(body).0;
            if !name.is_empty() {
                let from = self.giver(at);
                push(&mut self.blueprints, Got { name, at: at.into(), from }, 12);
            }
            return;
        }
        let Some(id) = field(meta, "MissionId: [", ']').filter(|id| id.len() == 36) else {
            return;
        };
        let step = field(meta, "ObjectiveId: [", ']').unwrap_or_default();
        match kind {
            "Contract Accepted" => {
                let (title, tags) = title(body);
                if title.is_empty() || self.held(id, at) {
                    return;
                }
                // A contract that carried over is announced again on login.
                self.recent.retain(|c| c.id != id);
                let contract = Contract {
                    id: id.into(),
                    title,
                    tags,
                    since: at.into(),
                    steps: vec![],
                    seen: earnings::stamp(at).unwrap_or_default(),
                    gone: None,
                };
                self.event(at, Kind::Accepted, &contract.title);
                push(&mut self.active, contract, 40);
            }
            "Contract Complete" => self.close(id, Phase::Done, at),
            "Contract Failed" => self.close(id, Phase::Failed, at),
            "Contract Withdrawn" => self.close(id, Phase::Withdrawn, at),
            "New Objective" => {
                self.held(id, at);
                self.step(id, step, body, Phase::Open);
            }
            "Objective Complete" => self.step(id, step, body, Phase::Done),
            "Objective Failed" => self.step(id, step, body, Phase::Failed),
            "Objective Withdrawn" => self.step(id, step, body, Phase::Withdrawn),
            _ => {}
        }
    }
    /// The contract finished just before this time. The game does not name it
    /// with the blueprint, so two of them give no answer.
    fn giver(&self, at: &str) -> String {
        let Some(at) = earnings::stamp(at) else {
            return String::new();
        };
        let mut near = self.recent.iter().filter(|c| {
            c.state == Phase::Done
                && earnings::stamp(&c.at).is_some_and(|end| (0..=REWARD).contains(&(at - end)))
        });
        match (near.next(), near.next()) {
            (Some(one), None) => one.title.clone(),
            _ => String::new(),
        }
    }
    fn event(&mut self, at: &str, kind: Kind, label: &str) {
        if let Some(at) = earnings::stamp(at) {
            self.events.push(Event {
                at,
                kind,
                amount: 0,
                count: 1,
                label: label.into(),
                place: String::new(),
            });
        }
    }
    fn step(&mut self, id: &str, step: &str, body: &str, state: Phase) {
        let Some(contract) = self.active.iter_mut().find(|c| c.id == id) else {
            return;
        };
        let text = title(body).0;
        let steps = &mut contract.steps;
        let known = steps.iter().position(|s| {
            if step.is_empty() {
                s.text == text
            } else {
                s.id == step
            }
        });
        // A step the game opens again moves to the end, as in its own list.
        let mut entry = known.map_or_else(
            || Step {
                id: step.into(),
                text: String::new(),
                state,
            },
            |n| steps.remove(n),
        );
        let place = known.filter(|_| state != Phase::Open || entry.state == Phase::Open);
        entry.state = state;
        if !text.is_empty() {
            entry.text = text;
        }
        steps.insert(place.unwrap_or(steps.len()), entry);
        if steps.len() > 40 {
            steps.remove(0);
        }
    }
    fn close(&mut self, id: &str, state: Phase, at: &str) {
        let Some(n) = self.active.iter().position(|c| c.id == id) else {
            return;
        };
        let done = self.active.remove(n);
        if state == Phase::Done {
            self.event(at, Kind::Contract, &done.title);
        }
        let entry = Closed {
            id: done.id,
            title: done.title,
            state,
            at: at.into(),
        };
        push(&mut self.recent, entry, 8);
    }
}

/// Read what the log gained since the last call. A new session starts over.
fn follow(path: &std::path::Path, board: &mut Board) -> std::io::Result<bool> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len < 128 {
        return Ok(false);
    }
    let tag = drivers::header(&mut file)?;
    let fresh = board.tag != tag || board.offset > len;
    if fresh {
        *board = Board {
            tag,
            offset: len.saturating_sub(REACH),
            ..Default::default()
        };
    }
    let start = board.offset;
    while board.offset < len {
        file.seek(SeekFrom::Start(board.offset))?;
        let mut buf = vec![];
        (&mut file)
            .take((len - board.offset).min(CHUNK))
            .read_to_end(&mut buf)?;
        let Some(last) = buf.iter().rposition(|c| *c == b'\n') else {
            break;
        };
        for row in String::from_utf8_lossy(&buf[..=last]).lines() {
            board.observe(row);
        }
        board.offset += last as u64 + 1;
    }
    Ok(fresh || board.offset != start)
}
/// Sales and refinery orders from the logs of earlier game sessions, so a job
/// goes on when Dogleg was not running. Oldest first. Kicks come along.
pub fn catch_up(dir: &str, since: i64) -> (Vec<Event>, Vec<i64>) {
    let from = std::time::UNIX_EPOCH + Duration::from_millis(since.max(0) as u64);
    let mut files: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .filter(|(at, path)| *at >= from && path.extension().is_some_and(|x| x == "log"))
        .collect();
    files.sort();
    let (mut events, mut kicks) = (vec![], vec![]);
    for (_, path) in files {
        let mut board = Board::default();
        let bytes = fs::read(path).unwrap_or_default();
        String::from_utf8_lossy(&bytes)
            .lines()
            .filter(|l| l.contains("CEntityComponent") || l.contains(" Work Order") || l.contains(earnings::CLAIM) || l.contains(KICK)
                || l.contains(GEID) || l.contains(WRECKED) || l.contains("Added notification \"Contract Accepted"))
            .for_each(|l| board.observe(l));
        events.append(&mut board.events);
        kicks.append(&mut board.kicks);
    }
    events.sort_by_key(|e| e.at);
    (events, kicks)
}
/// The contracts every display shows, and what the player said about them.
pub struct Desk {
    board: Mutex<Board>,
    marks: Mutex<Marks>,
    /// Without one, as in the simulator, marks last until the server stops.
    path: Option<String>,
}
impl Desk {
    pub fn open(mock: bool) -> Self {
        if mock {
            let mut board = Board::default();
            SAMPLE.lines().for_each(|row| board.observe(row));
            return Self {
                board: Mutex::new(board),
                marks: Default::default(),
                path: None,
            };
        }
        Self::at(".local/contracts-live.json")
    }
    fn at(path: &str) -> Self {
        let marks = crate::store::get(path);
        Self {
            board: Default::default(),
            marks: Mutex::new(marks),
            path: Some(path.into()),
        }
    }
    pub fn view(&self) -> Value {
        let board = self.board.lock().unwrap();
        board.view(&self.marks.lock().unwrap())
    }
    pub fn refinery(&self) -> Value {
        json!(self.board.lock().unwrap().refinery)
    }
    pub fn blueprints(&self) -> Vec<Got> {
        self.board.lock().unwrap().blueprints.clone()
    }
    /// Close an open contract, or say that it is still held.
    fn mark(&self, edit: &Edit, now: i64) -> Result<(), StatusCode> {
        let id = self
            .board
            .lock()
            .unwrap()
            .active
            .iter()
            .find(|c| key(&c.id) == edit.key)
            .map(|c| c.id.clone())
            .ok_or(StatusCode::NOT_FOUND)?;
        let mut marks = self.marks.lock().unwrap();
        // Change a copy, and keep it only when the write worked.
        let mut next = marks.clone();
        next.retain(|_, m| m.at > now - KEEP);
        next.insert(id, Mark { at: now, held: edit.held });
        if let Some(path) = &self.path {
            let tmp = format!("{path}.tmp");
            serde_json::to_vec(&next)
                .map_err(std::io::Error::other)
                .and_then(|text| fs::write(&tmp, text))
                .and_then(|_| fs::rename(&tmp, path))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        *marks = next;
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    key: String,
    held: bool,
}
/// The board, with the blueprints each open contract can give in place of its
/// kind.
fn shown(app: &App) -> Value {
    let mut board = app.contracts.view();
    for row in board["active"].as_array_mut().into_iter().flatten() {
        let kind = row["kind"].take();
        row["gives"] = app.blueprints.gives(kind.as_str());
        row.as_object_mut().map(|r| r.remove("kind"));
    }
    board
}
pub async fn get(State(app): State<Arc<App>>) -> Json<Value> {
    Json(shown(&app))
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    app.contracts.mark(&edit, earnings::now())?;
    Ok(Json(shown(&app)))
}
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    tokio::spawn(async move {
        let mut board = Board::default();
        let book = app.feed.earnings.clone();
        let dir = game::old_logs();
        let _ = tokio::task::spawn_blocking(move || {
            let dir = dir.to_string_lossy();
            book.record(&catch_up(&dir, book.since()).0);
            if let Some(since) = book.unread() {
                book.kicked(&catch_up(&dir, since).1, true);
            }
        })
        .await;
        loop {
            let state = app.clone();
            board = tokio::task::spawn_blocking(move || {
                if let Ok(true) = follow(&game::log(), &mut board) {
                    state.feed.earnings.merge(&board.events);
                    state.feed.earnings.kicked(&board.kicks, false);
                    *state.contracts.board.lock().unwrap() = board.clone();
                }
                board
            })
            .await
            .unwrap_or_default();
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "11111111-0000-4000-8000-00000000000a";
    fn note(text: &str, step: &str) -> String {
        format!(
            "<2026-12-21T19:41:04.186Z>{NOTICE}{text}: \" [1] to queue. New queue size: 1, MissionId: [{A}], ObjectiveId: [{step}] [Team_X]"
        )
    }
    #[test]
    fn sample_board() {
        let v = Desk::open(true).view();
        let active = v["active"].as_array().unwrap();
        assert_eq!(active.len(), 3);
        assert_eq!(active[0]["title"], "Neutralize Threat: Sample \"Pigpen\" Target");
        assert_eq!(active[0]["tags"], json!(["Blueprint", "150 Rep"]));
        assert_eq!(active[1]["steps"][0]["text"], "Deliver Sunset Berries to the clinic: 0/5");
        // The completion spans two lines in the log and is counted once.
        assert_eq!(
            active[2]["steps"],
            json!([
                {"text":"Collect the supplies at Seraphim Station","state":"done"},
                {"text":"Land at Port Tressler and hand over the supplies","state":"open"}
            ])
        );
        // Logged just before the contract is announced.
        assert_eq!(active[0]["kind"], "706aedbf-efdb-44f6-b075-f5d0d775ce37");
        assert!(active[2]["kind"].is_null());
        assert_eq!(v["recent"].as_array().unwrap().len(), 1);
        assert_eq!(v["recent"][0]["state"], "done");
        assert_eq!(v["blueprints"][0]["name"], "Testudo Legs Earthshake");
        assert_eq!(v["blueprints"][0]["from"], "Recover Personal Data");
        // No ids and no player names leave the server.
        let text = v.to_string();
        assert!(!text.contains("11111111") && !text.contains("PlayerId"));
    }
    #[test]
    fn own_wrecks_and_new_contracts() {
        let mut b = Board::default();
        let gone = |by: &str, why: &str| format!("<2026-12-27T06:02:23.342Z> [Notice] <Vehicle Destroyed> Vehicle 'ORIG_890Jump_Unmanned_Salvage_9' [9] class 'ORIG_890Jump_Unmanned_Salvage' (owner player [0], driver [0]) destroyed: reason [{why}] level [0] -> [2] flags [2030] killer 'Pilot' [{by}] authority [0] [Team_CGP4][Vehicle]");
        // Nobody is known to be the player yet.
        b.observe(&gone("77", "GameRules"));
        b.observe("<2026-12-27T04:35:25.017Z> [Notice] <AccountLoginCharacterStatus_Character> Character: createdAt 1 - updatedAt 1 - geid 77 - accountId 5 - name Pilot - state STATE_CURRENT [Team_GameServices][Login]");
        b.observe(&gone("78", "GameRules"));
        b.observe(&gone("77", "ShipItemCritical"));
        assert!(b.events.is_empty());
        b.observe(&gone("77", "GameRules"));
        // A contract announced again is not taken on again.
        b.observe(&note("Contract Accepted:  Haul", ""));
        b.observe(&note("Contract Accepted:  Haul", ""));
        let list: Vec<_> = b.events.iter().map(|e| (e.kind, e.label.as_str())).collect();
        assert_eq!(list, [(Kind::Wreck, "ORIG_890Jump"), (Kind::Accepted, "Haul")]);
    }
    #[test]
    fn blueprint_names_its_contract() {
        const B: &str = "11111111-0000-4000-8000-00000000000b";
        let at = |row: String, clock: &str| row.replace("19:41:04.186", clock);
        let mut b = Board::default();
        b.observe(&note("Contract Accepted:  First", ""));
        b.observe(&note("Contract Accepted:  Second", "").replace(A, B));
        b.observe(&at(note("Contract Complete: First", ""), "19:50:00.000"));
        b.observe(&at(note("Received Blueprint: One", ""), "19:50:06.700"));
        assert_eq!(b.blueprints[0].from, "First");
        // Much later it is no longer clear, and neither is one of two.
        b.observe(&at(note("Received Blueprint: Two", ""), "19:51:00.000"));
        assert_eq!(b.blueprints[0].from, "");
        b.observe(&at(note("Contract Complete: Second", ""), "19:50:05.000").replace(A, B));
        b.observe(&at(note("Received Blueprint: Three", ""), "19:50:07.000"));
        assert_eq!(b.blueprints[0].from, "");
        // A failed contract gives nothing.
        b.observe(&note("Contract Accepted:  Third", ""));
        b.observe(&at(note("Contract Failed: Third", ""), "20:00:00.000"));
        b.observe(&at(note("Received Blueprint: Four", ""), "20:00:01.000"));
        assert_eq!(b.blueprints[0].from, "");
    }
    #[test]
    fn steps_reopen_and_ends() {
        let mut b = Board::default();
        b.observe(&note("New Objective: Early", "x"));
        assert!(b.active.is_empty());
        b.observe(&note("Contract Accepted:  Haul", ""));
        b.observe(&note("Contract Accepted:  Haul", ""));
        assert_eq!(b.active.len(), 1);
        b.observe(&note("New Objective: Go: 0/2", "x"));
        b.observe(&note("New Objective: Go: 1/2", "x"));
        b.observe(&note("New Objective: Search", "y"));
        assert_eq!(b.active[0].steps.len(), 2);
        assert_eq!(b.active[0].steps[0].text, "Go: 1/2");
        b.observe(&note("Objective Complete: Go", "x"));
        assert_eq!(b.active[0].steps[0].state, Phase::Done);
        b.observe(&note("New Objective: Go", "x"));
        assert_eq!(b.active[0].steps[1].text, "Go");
        assert_eq!(b.active[0].steps[1].state, Phase::Open);
        b.observe(&format!("<2026-12-21T19:50:00.000Z> [Notice] <ObjectiveUpserted> Received ObjectiveUpserted push message for: mission_id {A} - objective_id y - state MISSION_OBJECTIVE_STATE_FAILED - created 0 - flags=ShowInLog| [Team]"));
        assert_eq!(b.active[0].steps[0].state, Phase::Failed);
        b.observe(&format!("<2026-12-21T19:51:00.000Z> [Notice] <EndMission> Ending mission for player. MissionId[{A}] Player[P] PlayerId[1] CompletionType[Abandon] Reason[Player left] [Team]"));
        assert!(b.active.is_empty());
        assert_eq!(b.recent[0].state, Phase::Abandoned);
        // Announced again after a new login: active, and gone from the results.
        b.observe(&note("Contract Accepted:  Haul", ""));
        assert_eq!((b.active.len(), b.recent.len()), (1, 0));
        // Text outside the game's own notification line is ignored.
        b.observe(&format!("chat {}", note("Contract Failed: Haul", "")));
        b.observe("<2026-12-21T19:51:00.000Z>    \"Contract Failed: Haul: \" [1]");
        assert_eq!(b.active.len(), 1);
        b.observe(&note("2 Refinery Work Orders have been Completed at Levski", ""));
        b.observe(&note("Refinery Work Order has been Completed at Levski", ""));
        assert_eq!(b.refinery[1].text, "2 at Levski");
        assert_eq!(b.refinery[0].text, "1 at Levski");
    }
    fn at(time: &str, text: &str) -> String {
        format!("<2026-12-21T{time}.000Z> {text}")
    }
    fn accepted(time: &str) -> String {
        note("Contract Accepted:  Haul", "").replace("19:41:04.186", &format!("{time}.000"))
    }
    const LEAVE: &str = "[Notice] <Channel Disconnected> cause=1 reason=\"x\" gamerules=\"SC_Default\" playerGEID=77 uptime_secs=1";
    const JOIN: &str = "[Notice] <Join PU> address[x] port[1] shard[y]";
    const SPAWN: &str = "[CSessionManager::OnClientSpawned] Spawned!";
    fn left(player: u32) -> String {
        format!("[Notice] <PlayerLeft> Received PlayerLeft push message for: mission_id {A} - player_id {player} [Team]")
    }
    fn count(v: &Value) -> (usize, usize) {
        let len = |k: &str| v[k].as_array().unwrap().len();
        (len("active"), len("recent"))
    }
    #[test]
    fn dropped_at_logout() {
        let none = Marks::new();
        let mut b = Board::default();
        b.observe(&accepted("10:00:00"));
        // During play the line proves nothing.
        b.observe(&at("10:01:00", &left(77)));
        assert_eq!(count(&b.view(&none)), (1, 0));
        b.observe(&at("10:02:00", LEAVE));
        // Another player leaving a shared contract is not this one's business.
        b.observe(&at("10:02:01", &left(78)));
        assert_eq!(count(&b.view(&none)), (1, 0));
        b.observe(&at("10:02:01", &left(77)));
        let v = b.view(&none);
        assert_eq!(count(&v), (0, 1));
        assert_eq!(v["recent"][0]["state"], "dropped");
        // The player can bring it back, until the game drops it once more.
        let when = earnings::stamp("2026-12-21T10:03:00Z").unwrap();
        let held = Marks::from([(A.to_owned(), Mark { at: when, held: true })]);
        assert_eq!(count(&b.view(&held)), (1, 0));
        assert_eq!(b.view(&held)["active"][0]["doubt"], false);
        b.observe(&at("10:04:00", LEAVE));
        b.observe(&at("10:04:01", &left(77)));
        assert_eq!(count(&b.view(&held)), (0, 1));
        // So does the game, by announcing it after the login.
        b.observe(&at("10:05:00", JOIN));
        b.observe(&accepted("10:05:40"));
        assert_eq!(count(&b.view(&none)), (1, 0));
        b.observe(&at("10:30:00", "later"));
        assert_eq!(b.view(&none)["active"][0]["doubt"], false);
    }
    #[test]
    fn kicked_for_inactivity() {
        let mut b = Board::default();
        let row = |why: &str, rules: &str| format!("<2026-12-24T17:09:01.706Z> [Notice] <Channel Disconnected> cause=30028 reason=\"Remote Disconnect - {why}\" gamerules=\"{rules}\" hostType=\"Replicant\" ");
        b.observe(&row("Player requested disconnect", "SC_Default"));
        b.observe(&row("player inactive", "SC_Frontend"));
        assert!(b.kicks.is_empty());
        b.observe(&row("player inactive", "SC_Default"));
        assert_eq!(b.kicks, [earnings::stamp("2026-12-24T17:09:01.706Z").unwrap()]);
    }
    #[test]
    fn unseen_after_login() {
        let none = Marks::new();
        let mut b = Board::default();
        b.observe(&accepted("10:00:00"));
        b.observe(&at("10:02:00", LEAVE));
        b.observe(&at("10:03:00", JOIN));
        b.observe(&at("10:03:40", SPAWN));
        b.observe(&at("10:04:39", "still loading"));
        assert_eq!(b.view(&none)["active"][0]["doubt"], false);
        b.observe(&at("10:04:41", "in the game"));
        assert_eq!(b.view(&none)["active"][0]["doubt"], true);
        let when = earnings::stamp("2026-12-21T10:05:00Z").unwrap();
        let mark = |held| Marks::from([(A.to_owned(), Mark { at: when, held })]);
        assert_eq!(b.view(&mark(true))["active"][0]["doubt"], false);
        let v = b.view(&mark(false));
        assert_eq!((count(&v), &v["recent"][0]["state"]), ((0, 1), &json!("abandoned")));
        // A late announcement or a new step shows that it is still held.
        b.observe(&note("New Objective: Go", "x").replace("19:41:04", "10:06:00"));
        assert_eq!(count(&b.view(&mark(false))), (1, 0));
        assert_eq!(b.view(&none)["active"][0]["doubt"], false);
        // The game's own result wins over any mark.
        b.observe(&note("Contract Complete: Haul", "").replace("19:41:04", "10:07:00"));
        assert_eq!(b.view(&mark(false))["recent"][0]["state"], "done");
    }
    #[test]
    fn marks_survive_a_restart() {
        let path = std::env::temp_dir().join(format!("dogleg-marks-{}", std::process::id()));
        let path = path.to_str().unwrap();
        let _ = fs::remove_file(path);
        let open = || {
            let desk = Desk::at(path);
            desk.board.lock().unwrap().observe(&accepted("10:00:00"));
            desk
        };
        let now = earnings::stamp("2026-12-21T11:00:00Z").unwrap();
        let desk = open();
        let mut edit = Edit { key: key(A), held: false };
        desk.mark(&edit, now).unwrap();
        assert_eq!(count(&desk.view()), (0, 1));
        let desk = open();
        assert_eq!(count(&desk.view()), (0, 1));
        assert!(!desk.view().to_string().contains(A));
        edit.held = true;
        desk.mark(&edit, now + 1000).unwrap();
        assert_eq!(count(&open().view()), (1, 0));
        edit.key = "unknown".into();
        assert_eq!(desk.mark(&edit, now), Err(StatusCode::NOT_FOUND));
        let _ = fs::remove_file(path);
    }
    #[test]
    #[ignore = "Reads this PC's current game log"]
    fn local_game_log() {
        let mut b = Board::default();
        assert!(follow(&game::log(), &mut b).unwrap());
        println!("{}", serde_json::to_string_pretty(&b.view(&Marks::new())).unwrap());
    }
    #[test]
    #[ignore = "Reads this PC's own game logs"]
    fn local_jobs() {
        let dir = std::env::var("DOGLEG_GAME").unwrap_or("../StarCitizen/LIVE".into());
        let mut book = crate::jobs::Book::default();
        let now = earnings::now();
        let since = book.since(now);
        let clock = std::time::Instant::now();
        book.record(&catch_up(&(dir.clone() + "/logbackups"), since).0);
        println!("old logs read in {:?}", clock.elapsed());
        let mut board = Board::default();
        follow(std::path::Path::new(&(dir + "/Game.log")), &mut board).unwrap();
        book.record(&board.events);
        for j in book.view(now).as_array().unwrap() {
            println!("{} {} earned {} from {} sales, ready {}", j["work"], j["stage"], j["earned"], j["sales"].as_array().unwrap().len(), j["ready"]);
        }
    }
    #[test]
    fn follows_and_restarts() {
        let path = std::env::temp_dir().join(format!("dogleg-contracts-{}", std::process::id()));
        let path = path.as_path();
        let head = "x".repeat(200) + "\n";
        fs::write(path, head.clone() + &note("Contract Accepted:  One", "") + "\npart").unwrap();
        let mut b = Board::default();
        assert!(follow(path, &mut b).unwrap());
        assert_eq!(b.active.len(), 1);
        assert!(!follow(path, &mut b).unwrap());
        fs::write(path, "y".repeat(200) + "\n").unwrap();
        assert!(follow(path, &mut b).unwrap());
        assert!(b.active.is_empty());
        let _ = fs::remove_file(path);
    }
}
