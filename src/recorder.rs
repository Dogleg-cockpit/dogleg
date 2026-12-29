//! Local, explicitly armed, single-player rolling instrument log.
use crate::{App, control::Access, devices::protect};
use anyhow::{Result, ensure};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, SyncSender, sync_channel},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::oneshot;

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    hours: u32,
    mib: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            hours: 24,
            mib: 256,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub(crate) op: String,
    pub(crate) id: Option<i64>,
}
type Reply = Result<Value, StatusCode>;
enum Message {
    Sample(Instant, String, Value),
    End,
    Command(Request, oneshot::Sender<Reply>),
}
#[derive(Clone)]
pub struct Recorder {
    tx: SyncSender<Message>,
    armed: Arc<AtomicBool>,
    overrun: Arc<AtomicBool>,
}
struct Flight {
    key: String,
    start: Instant,
    part: u32,
}
struct Session {
    flight: Flight,
    id: i64,
    ship: String,
    start: Instant,
    last: Instant,
    count: u64,
    seq: crate::frame::Sequence,
    batch: Vec<Value>,
    counter: crate::flight_totals::Counter,
    class: String,
    weapons: Option<crate::hangar::Weapons>,
}
struct Log {
    db: Connection,
    limits: Limits,
    build: String,
    session: Option<Session>,
    fault: bool,
    automatic: bool,
    preference: Option<std::path::PathBuf>,
    clock: Instant,
    hangar: Option<Arc<crate::hangar::Hangar>>,
    /// The flight that closed last: segment, final sample and when it closed.
    recent: Option<(i64, u64, Instant)>,
    /// The headings of the list as they were opened last, each beside its
    /// sealed form. The History page asks every two seconds, and opening a
    /// seal is a call to Windows for every one of up to 200 flights.
    opened: std::collections::HashMap<i64, (Vec<u8>, Value)>,
}
/// A crash or death closes the flight at once. Its final sample stays
/// markable this long, and so does the last sample of a stalled stream.
const MARK_AFTER: Duration = Duration::from_secs(180);
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
fn seal(v: &impl serde::Serialize) -> Result<Vec<u8>> {
    protect(&mut serde_json::to_vec(v)?, true)
}
fn unseal(mut data: Vec<u8>) -> Result<Value> {
    Ok(serde_json::from_slice(&protect(&mut data, false)?)?)
}

/// Signs of a fight in one number, so a quiet sample carries nothing: a hit
/// warning is 1, a missile warning 2 and own gunfire 4.
fn fire(d: &Value) -> Option<u8> {
    let warned = |k: &str| matches!(d["warnings"][k].as_i64(), Some(3..=6));
    let shots = d["gunfire"].as_f64().is_some_and(|g| g > 0.);
    let n = warned("hit") as u8 + 2 * warned("missile") as u8 + 4 * shots as u8;
    (n > 0).then_some(n)
}
impl Recorder {
    pub fn start(
        path: &str,
        limits: Limits,
        build: String,
        hangar: Option<Arc<crate::hangar::Hangar>>,
    ) -> Result<Self> {
        let mut log = Log::open(path, limits, build)?;
        log.hangar = hangar;
        if let Err(e) = log.recalculate() {
            tracing::warn!(error=%e,"Previous flight statistics need repair");
        }
        if let Err(e) = log.recover() {
            tracing::warn!(error=%e,"Interrupted flights were not counted");
        }
        let (tx, rx) = sync_channel(512);
        let armed = Arc::new(AtomicBool::new(log.automatic));
        let overrun = Arc::new(AtomicBool::new(false));
        let handle = Self {
            tx,
            armed: armed.clone(),
            overrun: overrun.clone(),
        };
        std::thread::Builder::new()
            .name("instrument-log".into())
            .spawn(move || {
                let mut cleanup = Instant::now();
                loop {
                    let msg = rx.recv_timeout(Duration::from_millis(500));
                    if overrun.swap(false, Ordering::SeqCst) {
                        let _ = log.finish();
                        log.fault = true;
                        armed.store(false, Ordering::SeqCst);
                    }
                    let disconnected = matches!(&msg, Err(RecvTimeoutError::Disconnected));
                    // A panic in here counts as a storage error: the recording
                    // ends as faulty, and this thread goes on answering.
                    let work = std::panic::AssertUnwindSafe(|| {
                        if cleanup.elapsed() >= Duration::from_secs(60) {
                            log.prune()?;
                            cleanup = Instant::now();
                        }
                        match msg {
                            Ok(Message::Sample(at, ship, sample))
                                if armed.load(Ordering::SeqCst) =>
                            {
                                log.append(at, ship, sample)?
                            }
                            Ok(Message::End) => log.finish()?,
                            Ok(Message::Command(req, reply)) => {
                                if reply.is_closed() {
                                    return Ok(());
                                }
                                // Only starting and stopping may end a recording
                                // when they fail. A list that cannot be read, or a
                                // flight that cannot be deleted, must not.
                                let vital = matches!(req.op.as_str(), "arm" | "auto" | "stop");
                                let response = match log.command(req, &armed) {
                                    Err(why) if !vital => {
                                        tracing::warn!(error=%why, "Recorder request failed");
                                        Err(StatusCode::INTERNAL_SERVER_ERROR)
                                    }
                                    done => done?,
                                };
                                let _ = reply.send(response);
                            }
                            Err(RecvTimeoutError::Timeout) => log.flush()?,
                            _ => {}
                        }
                        Ok(())
                    });
                    let result: Result<()> = std::panic::catch_unwind(work)
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("The recorder stopped on a fault")));
                    if result.is_err() {
                        armed.store(false, Ordering::SeqCst);
                        if let Some(s) = log.session.take() {
                            let _ = log.db.execute(
                                "UPDATE sessions SET closed=2 WHERE id=? AND frames>0",
                                [s.id],
                            );
                            let _ = log
                                .db
                                .execute("DELETE FROM sessions WHERE id=? AND frames=0", [s.id]);
                        }
                        log.fault = true;
                        tracing::warn!("Local capture stopped after storage error");
                    }
                    if disconnected {
                        let _ = log.finish();
                        break;
                    }
                }
            })?;
        Ok(handle)
    }
    fn offer(&self, m: Message) {
        if self.tx.try_send(m).is_err() {
            self.armed.store(false, Ordering::SeqCst);
            self.overrun.store(true, Ordering::SeqCst);
        }
    }
    pub fn end(&self) {
        if self.armed.load(Ordering::SeqCst) {
            self.offer(Message::End)
        }
    }
    pub fn capture(&self, f: &sc_telemetry_proto::v1::TelemetryStreamResponse, d: &Value, n: u64) {
        if !self.armed.load(Ordering::SeqCst) {
            return;
        }
        if !f.game.as_ref().is_some_and(|g| g.state == 3)
            || d["movement"] == "On foot"
            || d["movement"] == "EVA"
        {
            self.end();
            return;
        }
        let Some(name) = d["ship"].as_str() else {
            self.end();
            return;
        };
        let mut v = json!({"seq":n,"utc":f.header.as_ref().map(|h|h.game_time_unix_ms).filter(|x|*x>0),
    "quantum":f.vehicle.as_ref().and_then(|v|v.state.as_ref()?.quantum_travel.as_ref()).map(|q|q.state)});
        for k in [
            "vehicleType",
            "vehicleClass",
            "pilotWeapons",
            "role",
            "speed",
            "heading",
            "altitude",
            "radar",
            "distance",
            "climb",
            "g",
            "shield",
            "faces",
            "health",
            "boost",
            "boostCritical",
            "h2",
            "qt",
            "landed",
            "gear",
            "mode",
            "vtol",
            "fps",
            "server",
            "ping",
            "operator",
        ] {
            if !d[k].is_null() {
                v[k] = d[k].clone();
            }
        }
        if let Some(fire) = fire(d) {
            v["fire"] = json!(fire);
        }
        self.offer(Message::Sample(Instant::now(), name.to_owned(), v))
    }
    pub(crate) async fn ask(&self, req: Request) -> Reply {
        let (send, recv) = oneshot::channel();
        self.tx
            .try_send(Message::Command(req, send))
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        recv.await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    }
}
/// A recorded flight, or a part of one, read back for another record.
pub struct Past {
    pub start: i64,
    pub ship: String,
    pub build: String,
    pub samples: Vec<Value>,
}
/// Closed recordings begun after `from` and before `until`, oldest first. Each
/// is read in one short query, so a flight being recorded never waits for it.
pub fn past(path: &str, from: i64, until: i64) -> Result<impl Iterator<Item = Past> + use<>> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let rows = db
        .prepare("SELECT id,started,meta FROM sessions WHERE closed!=0 AND started>? AND started<? ORDER BY id")?
        .query_map([from, until], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<Vec<(i64, i64, Vec<u8>)>>>()?;
    let one = move |(id, start, meta): (i64, i64, Vec<u8>)| -> Result<Past> {
        let meta = unseal(meta)?;
        let batches = db
            .prepare("SELECT data FROM batches WHERE session=? ORDER BY n")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<Vec<u8>>>>()?;
        let mut samples = vec![];
        for b in batches {
            if let Value::Array(mut batch) = unseal(b)? {
                samples.append(&mut batch);
            }
        }
        let text = |k: &str| meta[k].as_str().unwrap_or_default().to_owned();
        Ok(Past { start, ship: text("ship"), build: text("build"), samples })
    };
    // One that cannot be read is left out.
    Ok(rows.into_iter().filter_map(move |r| one(r).ok()))
}
impl Log {
    fn open(path: &str, limits: Limits, build: String) -> Result<Self> {
        ensure!(
            (1..=72).contains(&limits.hours) && (32..=2048).contains(&limits.mib),
            "Recorder limits must be 1–72 hours and 32–2048 MiB"
        );
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON; PRAGMA synchronous=FULL;
   CREATE TABLE IF NOT EXISTS sessions(id INTEGER PRIMARY KEY AUTOINCREMENT, started INTEGER, meta BLOB, duration INTEGER DEFAULT 0, frames INTEGER DEFAULT 0, gaps INTEGER DEFAULT 0, duplicates INTEGER DEFAULT 0, closed INTEGER DEFAULT 0);
   CREATE TABLE IF NOT EXISTS batches(session INTEGER REFERENCES sessions(id) ON DELETE CASCADE, n INTEGER, data BLOB, PRIMARY KEY(session,n));
   CREATE TABLE IF NOT EXISTS markers(session INTEGER REFERENCES sessions(id) ON DELETE CASCADE, n INTEGER, PRIMARY KEY(session,n));
   UPDATE sessions SET closed=2 WHERE closed=0; DELETE FROM sessions WHERE frames=0;")?;
        let bytes: i64 = db.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        db.pragma_update(None, "max_page_count", limits.mib as i64 * 1048576 / bytes)?;
        let preference =
            (path != ":memory:").then(|| std::path::Path::new(path).with_extension("auto"));
        let automatic = preference
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .is_some_and(|s| s.trim() == "ships");
        let log = Self {
            automatic,
            preference,
            clock: Instant::now(),
            db,
            limits,
            build,
            session: None,
            fault: false,
            hangar: None,
            recent: None,
            opened: Default::default(),
        };
        log.prune()?;
        Ok(log)
    }
    fn recalculate(&self) -> Result<()> {
        // Replay only retained, normally closed format 2/3 captures made before the timing fix.
        // Never rewrite sample batches, markers or existing assignment tokens.
        let rows = self
            .db
            .prepare("SELECT id,meta FROM sessions WHERE closed=1 ORDER BY id")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut prev: Option<(String, crate::flight_totals::Counter)> = None;
        for (id, bytes) in rows {
            let mut meta = unseal(bytes)?;
            if !matches!(meta["format"].as_i64(), Some(2 | 3)) || meta["timing"] == 2 {
                prev = None;
                continue;
            }
            let key = meta["flight"].as_str().unwrap_or("").to_string();
            let offset = meta["offset"].as_u64().unwrap_or_default();
            let mut counter = prev
                .take()
                .filter(|(k, _)| !key.is_empty() && *k == key)
                .map(|(_, c)| c)
                .unwrap_or_default();
            let mut stmt = self
                .db
                .prepare("SELECT data FROM batches WHERE session=? ORDER BY n")?;
            for row in stmt.query_map([id], |r| r.get::<_, Vec<u8>>(0))? {
                let batch = unseal(row?)?;
                for sample in batch
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("Invalid batch"))?
                {
                    if let Some(t) = sample["t"].as_u64() {
                        counter.observe(sample, offset + t)
                    }
                }
            }
            prev = Some((key, counter.continuation()));
            if counter.totals.segments > 0 {
                if let (Some(h), Some(token)) = (&self.hangar, meta["token"].as_str()) {
                    h.repair_credit(
                        token,
                        &serde_json::from_value(meta["stats"].clone())?,
                        &counter.totals,
                    )?;
                } else if meta["token"].is_null() {
                    meta["token"] = json!(format!("{:032x}", rand::random::<u128>()));
                }
                meta["stats"] = json!(counter.totals);
            }
            meta["timing"] = json!(2);
            self.db.execute(
                "UPDATE sessions SET meta=? WHERE id=?",
                params![seal(&meta)?, id],
            )?;
        }
        Ok(())
    }
    /// A stop in the middle of a flight leaves its last part without totals.
    /// The samples are there, so count them once and credit the ship.
    fn recover(&self) -> Result<()> {
        let rows = self
            .db
            .prepare("SELECT id,meta FROM sessions WHERE closed=2 ORDER BY id")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, bytes) in rows {
            let mut meta = unseal(bytes)?;
            if meta["timing"] != 2 || meta["recovered"] == true || !meta["token"].is_null() {
                continue;
            }
            let mut counter = crate::flight_totals::Counter::default();
            let mut stmt = self
                .db
                .prepare("SELECT data FROM batches WHERE session=? ORDER BY n")?;
            for row in stmt.query_map([id], |r| r.get::<_, Vec<u8>>(0))? {
                for sample in unseal(row?)?.as_array().into_iter().flatten() {
                    if let Some(t) = sample["t"].as_u64() {
                        counter.observe(sample, t);
                    }
                }
            }
            let totals = counter.totals;
            let token = format!("{:032x}", rand::random::<u128>());
            meta["recovered"] = json!(true);
            if totals.segments > 0 {
                meta["stats"] = json!(totals);
                meta["token"] = json!(token);
            }
            self.db.execute(
                "UPDATE sessions SET meta=? WHERE id=?",
                params![seal(&meta)?, id],
            )?;
            if totals.segments > 0
                && let Some(h) = &self.hangar
            {
                let text = |k: &str| meta[k].as_str().unwrap_or_default();
                h.credit(text("ship"), text("class"), id, token, &totals, None);
            }
        }
        Ok(())
    }
    fn prune(&self) -> Result<()> {
        self.db.execute(
            "DELETE FROM sessions WHERE closed!=0 AND (started<? OR id IN (SELECT id FROM sessions ORDER BY id DESC LIMIT -1 OFFSET 200))",
            [now() - self.limits.hours as i64 * 3600000],
        )?;
        loop {
            let used:i64=self.db.query_row("SELECT (page_count-freelist_count)*page_size FROM pragma_page_count,pragma_freelist_count,pragma_page_size",[],|r|r.get(0))?;
            if used < (self.limits.mib as i64 - 2) * 1048576 {
                break;
            }
            ensure!(
                self.db.execute(
                    "DELETE FROM sessions WHERE id=(SELECT min(id) FROM sessions WHERE closed!=0)",
                    []
                )? != 0,
                "Storage full"
            );
        }
        Ok(())
    }
    fn append(&mut self, at: Instant, ship: String, mut v: Value) -> Result<()> {
        if self.automatic && (v["vehicleType"] != 1 || ship.trim().is_empty()) {
            return self.finish();
        }
        let n = v["seq"].as_u64().unwrap();
        let class = v
            .as_object_mut()
            .unwrap()
            .remove("vehicleClass")
            .and_then(|c| c.as_str().map(String::from))
            .unwrap_or_default();
        let mut counter = Default::default();
        let mut continuation = None;
        if self.session.as_ref().is_some_and(|s| {
            s.ship != ship
                || s.class != class
                || s.count >= 12000
                || at.duration_since(s.start) >= Duration::from_secs(600)
                || s.seq.last.is_some_and(|last| n < last)
        }) {
            // Preserve adjacent pilot readings across a size/time split only.
            if let Some(s) = &self.session
                && s.ship == ship
                && s.class == class
                && s.seq.last.is_some_and(|last| last <= n)
            {
                counter = s.counter.continuation();
                continuation = Some(Flight {
                    key: s.flight.key.clone(),
                    start: s.flight.start,
                    part: s.flight.part + 1,
                });
            }
            self.finish()?;
        }
        if self.session.is_none() {
            self.prune()?;
            let flight = continuation.unwrap_or_else(|| Flight {
                key: format!("{:032x}", rand::random::<u128>()),
                start: at,
                part: 1,
            });
            let offset = at.duration_since(flight.start).as_millis() as u64;
            let meta = seal(
                &json!({"ship":ship,"build":self.build,"schema":"sc.game.telemetry.v1 · 6142464","format":3,"timing":2,"class":class,"flight":flight.key,"part":flight.part,"offset":offset}),
            )?;
            self.db.execute(
                "INSERT INTO sessions(started,meta) VALUES(?,?)",
                params![now(), meta],
            )?;
            self.session = Some(Session {
                flight,
                id: self.db.last_insert_rowid(),
                ship,
                start: at,
                last: at,
                count: 0,
                seq: Default::default(),
                batch: vec![],
                counter,
                weapons: None,
                class,
            });
        }
        let s = self.session.as_mut().unwrap();
        v["t"] = json!(at.duration_since(s.start).as_millis() as i64);
        if let Some(names) = v.as_object_mut().unwrap().remove("pilotWeapons")
            && v["role"] == 1
            && v["vehicleType"] == 1
        {
            let names: Vec<String> = serde_json::from_value(names)?;
            if !names.is_empty() {
                s.weapons = Some(crate::hangar::Weapons {
                    names,
                    at: now(),
                    token: String::new(),
                });
            }
        }
        s.last = at;
        s.seq.observe(n);
        s.count += 1;
        s.counter
            .observe(&v, at.duration_since(self.clock).as_millis() as u64);
        s.batch.push(v);
        if s.batch.len() >= 10 || s.count == 1 {
            self.flush()?;
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<()> {
        let Some(s) = self.session.as_mut() else {
            return Ok(());
        };
        if s.batch.is_empty() {
            return Ok(());
        }
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO batches VALUES(?,?,?)",
            params![s.id, s.count as i64, seal(&s.batch)?],
        )?;
        tx.execute(
            "UPDATE sessions SET duration=?,frames=?,gaps=?,duplicates=? WHERE id=?",
            params![
                s.last.duration_since(s.start).as_millis() as i64,
                s.count as i64,
                s.seq.gaps as i64,
                s.seq.duplicates as i64,
                s.id
            ],
        )?;
        tx.commit()?;
        s.batch.clear();
        if s.count % 100 < 10 {
            self.prune()?;
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        self.flush()?;
        if let Some(s) = self.session.take() {
            let mut meta = unseal(self.db.query_row(
                "SELECT meta FROM sessions WHERE id=?",
                [s.id],
                |r| r.get(0),
            )?)?;
            let totals = s.counter.totals;
            let mut weapons = s.weapons;
            let token = format!("{:032x}", rand::random::<u128>());
            if totals.segments > 0 {
                meta["stats"] = json!(totals);
                meta["token"] = json!(token);
                if let Some(w) = weapons.as_mut() {
                    w.token = token.clone();
                    meta["weapons"] = json!(w);
                }
            }
            self.db.execute(
                "UPDATE sessions SET closed=1,meta=? WHERE id=?",
                params![seal(&meta)?, s.id],
            )?;
            if totals.segments > 0
                && let Some(h) = &self.hangar
            {
                h.credit(&s.ship, &s.class, s.id, token, &totals, weapons);
            }
            if s.count > 0 {
                self.recent = Some((s.id, s.count - 1, Instant::now()));
            }
        }
        Ok(())
    }
    /// The sample a mark would land on now: (segment, sample, flight ended).
    fn markable(&self) -> Option<(i64, u64, bool)> {
        match &self.session {
            Some(s) => (s.count > 0 && s.last.elapsed() <= MARK_AFTER)
                .then(|| (s.id, s.count - 1, false)),
            None => self
                .recent
                .filter(|(_, _, closed)| closed.elapsed() <= MARK_AFTER)
                .map(|(id, n, _)| (id, n, true)),
        }
    }
    fn set_auto(&mut self, on: bool) -> Result<()> {
        if let Some(path) = &self.preference {
            if on {
                std::fs::write(path, b"ships")?;
            } else if let Err(e) = std::fs::remove_file(path)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err(e.into());
            }
        }
        self.automatic = on;
        Ok(())
    }
    fn command(&mut self, req: Request, armed: &AtomicBool) -> Result<Reply> {
        let id = req.id.unwrap_or(-1);
        match req.op.as_str() {
            "arm" | "auto" => {
                self.prune()?;
                let automatic = req.op == "auto";
                if automatic != self.automatic {
                    self.finish()?;
                    self.set_auto(automatic)?;
                }
                self.fault = false;
                armed.store(true, Ordering::SeqCst);
            }
            "stop" => {
                armed.store(false, Ordering::SeqCst);
                let closed = self.finish();
                // A deliberate stop is no crash. Offer no mark for its end.
                self.recent = None;
                self.set_auto(false)?;
                closed?;
            }
            "mark" => {
                self.flush()?;
                let Some((segment, sample, _)) = self.markable() else {
                    return Ok(Err(StatusCode::CONFLICT));
                };
                // A closed flight may have been deleted or expired since.
                if !self.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?)",
                    [segment],
                    |r| r.get::<_, bool>(0),
                )? {
                    self.recent = None;
                    return Ok(Err(StatusCode::CONFLICT));
                }
                self.db.execute(
                    "INSERT OR IGNORE INTO markers VALUES(?,?)",
                    params![segment, sample as i64],
                )?;
            }
            "deleteFlight" => {
                // Match only the encrypted flight key. Never infer membership from ship or date.
                let tx = self.db.transaction()?;
                let mut ids = vec![];
                {
                    let mut stmt = tx.prepare("SELECT id,closed,meta FROM sessions")?;
                    let mut rows = stmt.query([])?;
                    let mut members = vec![];
                    while let Some(row) = rows.next()? {
                        let meta = unseal(row.get(2)?)?;
                        members.push((
                            row.get::<_, i64>(0)?,
                            row.get::<_, i64>(1)?,
                            meta["flight"].as_str().map(str::to_owned),
                        ));
                    }
                    let Some((_, _, key)) = members.iter().find(|m| m.0 == id) else {
                        return Ok(Err(StatusCode::NOT_FOUND));
                    };
                    for (other, closed, k) in &members {
                        if *other == id || key.is_some() && key == k {
                            if *closed == 0 {
                                return Ok(Err(StatusCode::CONFLICT));
                            }
                            ids.push(*other);
                        }
                    }
                }
                for item in ids {
                    tx.execute("DELETE FROM sessions WHERE id=?", [item])?;
                }
                tx.commit()?;
            }
            "delete" => {
                if self
                    .db
                    .execute("DELETE FROM sessions WHERE id=? AND closed!=0", [id])?
                    == 0
                {
                    return Ok(Err(StatusCode::CONFLICT));
                }
            }
            "read" => {
                if !self.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND closed!=0)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Ok(Err(StatusCode::NOT_FOUND));
                }
                let mut frames = Vec::new();
                let mut stmt = self
                    .db
                    .prepare("SELECT data FROM batches WHERE session=? ORDER BY n")?;
                for row in stmt.query_map([id], |r| r.get::<_, Vec<u8>>(0))? {
                    let Value::Array(mut batch) = unseal(row?)? else {
                        anyhow::bail!("Invalid recording")
                    };
                    frames.append(&mut batch);
                }
                let markers = self
                    .db
                    .prepare("SELECT n FROM markers WHERE session=? ORDER BY n")?
                    .query_map([id], |r| r.get::<_, i64>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                return Ok(Ok(json!({"frames":frames,"markers":markers})));
            }
            "status" | "list" => {}
            _ => return Ok(Err(StatusCode::BAD_REQUEST)),
        }
        let mut out = json!({"automatic":self.automatic,"armed":armed.load(Ordering::SeqCst),"active":self.session.as_ref().map(|s|s.id),"fault":self.fault,"hours":self.limits.hours,"mib":self.limits.mib,
            "mark":self.markable().map(|(_,_,ended)|if ended{"ended"}else{"live"})});
        if req.op == "list" {
            let mut stmt=self.db.prepare("SELECT id,started,meta,duration,frames,gaps,duplicates,closed,(SELECT count(*) FROM markers WHERE session=sessions.id) FROM sessions ORDER BY id DESC LIMIT 200")?;
            let mut rows = stmt.query([])?;
            let mut history = vec![];
            let mut opened = std::collections::HashMap::new();
            while let Some(r) = rows.next()? {
                let (id, sealed): (i64, Vec<u8>) = (r.get(0)?, r.get(2)?);
                let mut meta = match self.opened.remove(&id) {
                    Some((was, meta)) if was == sealed => meta,
                    _ => unseal(sealed.clone())?,
                };
                opened.insert(id, (sealed, meta.clone()));
                for (index, key) in [
                    (0, "id"),
                    (1, "start"),
                    (3, "duration"),
                    (4, "count"),
                    (5, "gaps"),
                    (6, "duplicates"),
                    (7, "closed"),
                    (8, "marks"),
                ] {
                    meta[key] = json!(r.get::<_, i64>(index)?);
                }
                history.push(meta);
            }
            // Only what is on the list now stays.
            self.opened = opened;
            out["sessions"] = Value::Array(history);
        }
        Ok(Ok(out))
    }
}
pub async fn api(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(req): Json<Request>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let recorder = app
        .feed
        .recorder
        .as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    recorder.ask(req).await.map(Json)
}
#[test]
fn a_fight_leaves_a_mark_and_quiet_leaves_none() {
    assert_eq!(fire(&json!({"warnings":{"hit":2,"missile":null},"gunfire":0.0})), None);
    assert_eq!(fire(&json!({"warnings":{"hit":5,"missile":2},"gunfire":0.4})), Some(5));
    assert_eq!(fire(&json!({"warnings":{"hit":1,"missile":6}})), Some(2));
    assert_eq!(fire(&json!({})), None);
}
#[test]
fn interrupted_and_retention() -> Result<()> {
    std::fs::create_dir_all(".tools")?;
    let path = format!(".tools/capture-test-{}.db", rand::random::<u64>());
    let open = || Log::open(&path, Limits::default(), "build".into());
    {
        let mut log = open()?;
        let at = Instant::now();
        log.append(at, "SensitiveTestShip".into(), json!({"seq":1,"speed":12}))?;
        log.append(
            at + Duration::from_secs(601),
            "SensitiveTestShip".into(),
            json!({"seq":2,"speed":15}),
        )?;
    }
    assert!(!String::from_utf8_lossy(&std::fs::read(&path)?).contains("SensitiveTestShip"));
    {
        let log = open()?;
        assert_eq!(
            log.db
                .query_row("SELECT count(*) FROM sessions WHERE closed=2", [], |r| r
                    .get::<_, i64>(0))?,
            1
        );
        log.db.execute("UPDATE sessions SET started=0", [])?;
        log.prune()?;
        assert_eq!(
            log.db
                .query_row("SELECT count(*) FROM batches", [], |r| r.get::<_, i64>(0))?,
            0
        );
    }
    std::fs::remove_file(path)?;
    Ok(())
}
#[test]
fn interrupted_flight_is_counted_once() -> Result<()> {
    let mut log = Log::open(":memory:", Default::default(), "test".into())?;
    let start = Instant::now();
    for i in 0..20u64 {
        log.append(start+Duration::from_millis(i*50),"A".into(),json!({"seq":i+1,"vehicleType":1,"role":1,"landed":i<5,"quantum":1,"speed":50}))?;
    }
    log.flush()?;
    // What the next start finds after a stop in the air.
    log.db.execute("UPDATE sessions SET closed=2", [])?;
    let saved = |log: &Log| -> Result<Value> {
        unseal(
            log.db
                .query_row("SELECT meta FROM sessions", [], |r| r.get(0))?,
        )
    };
    assert!(saved(&log)?["stats"].is_null());
    log.recover()?;
    let first = saved(&log)?;
    assert_eq!(first["stats"]["takeoffs"], 1);
    assert_eq!(first["stats"]["airborne"], 700);
    log.recover()?;
    assert_eq!(saved(&log)?, first);
    Ok(())
}
#[test]
fn mark_after_flight_end() -> Result<()> {
    let mut log = Log::open(":memory:", Limits::default(), "mock".into())?;
    let armed = AtomicBool::new(true);
    let ask = |op: &str, id| Request { op: op.into(), id };
    assert_eq!(
        log.command(ask("mark", None), &armed)?,
        Err(StatusCode::CONFLICT)
    );
    let at = Instant::now();
    for n in 1..=3 {
        log.append(at, "Mock".into(), json!({"seq":n,"speed":12}))?;
    }
    let status = log.command(ask("status", None), &armed)?.unwrap();
    assert_eq!(status["mark"], "live");
    let id = status["active"].as_i64().unwrap();
    // A crash or death closes the flight before the pilot can reach the button.
    log.finish()?;
    let status = log.command(ask("status", None), &armed)?.unwrap();
    assert!(status["active"].is_null());
    assert_eq!(status["mark"], "ended");
    log.command(ask("mark", None), &armed)?.unwrap();
    let page = log.command(ask("read", Some(id)), &armed)?.unwrap();
    assert_eq!(page["markers"], json!([2]));
    // A new flight takes the mark from then on.
    log.append(at, "Mock".into(), json!({"seq":4,"speed":12}))?;
    log.command(ask("mark", None), &armed)?.unwrap();
    assert_eq!(
        log.command(ask("read", Some(id)), &armed)?.unwrap()["markers"],
        json!([2])
    );
    log.finish()?;
    let last = id + 1;
    assert_eq!(
        log.command(ask("read", Some(last)), &armed)?.unwrap()["markers"],
        json!([0])
    );
    // A deleted flight takes no mark and is no storage fault.
    log.command(ask("delete", Some(last)), &armed)?.unwrap();
    assert_eq!(
        log.command(ask("mark", None), &armed)?,
        Err(StatusCode::CONFLICT)
    );
    let status = log.command(ask("status", None), &armed)?.unwrap();
    assert!(status["mark"].is_null() && status["fault"] == false);
    Ok(())
}
#[test]
fn full_segment_roundtrip() -> Result<()> {
    let mut log = Log::open(":memory:", Limits { hours: 1, mib: 32 }, "mock".into())?;
    let start = Instant::now();
    for i in 0..12001u64 {
        log.append(start+Duration::from_millis(i*49),"Mock".into(),json!({"seq":i,"speed":343.1,"faces":[0.1,0.7,1.0,0.0],"boost":0.7,"altitude":3080.0,"shield":0.7,"heading":90.0,"climb":-3.5,"health":0.94,"landed":false,"fps":60.0,"qt":0.87,"h2":0.95,"mode":2,"g":1.1,"ping":85,"gear":1,"server":27.4,"operator":2,"quantum":2}))?;
    }
    assert_eq!(log.session.as_ref().unwrap().count, 1);
    let page = log
        .command(
            Request {
                op: "read".into(),
                id: Some(1),
            },
            &AtomicBool::new(true),
        )?
        .unwrap();
    assert_eq!(page["frames"].as_array().unwrap().len(), 12000);
    assert_eq!(page["frames"][11999]["seq"], 11999);
    assert_eq!(page["frames"][11999]["t"], 11999 * 49);
    Ok(())
}

#[test]
fn landing_on_rollover() -> Result<()> {
    let mut log = Log::open(":memory:", Default::default(), "test".into())?;
    let start = Instant::now();
    for (seq, ms, landed) in [(1, 0, false), (2, 599950, false), (3, 600000, true)] {
        log.append(
            start + Duration::from_millis(ms),
            "A".into(),
            json!({"seq":seq,"role":1,"vehicleType":1,"landed":landed}),
        )?;
    }
    assert_eq!(log.session.as_ref().unwrap().counter.totals.landings, 1);
    log.finish()?;
    log.append(
        start + Duration::from_millis(600050),
        "A".into(),
        json!({"seq":4,"role":1,"vehicleType":1,"landed":false}),
    )?;
    assert_eq!(log.session.as_ref().unwrap().counter.totals.takeoffs, 0);
    Ok(())
}

#[test]
fn continuous_flight_only() -> Result<()> {
    let mut log = Log::open(":memory:", Default::default(), "test".into())?;
    let start = Instant::now();
    let armed = AtomicBool::new(true);
    let req = |op: &str| Request {
        op: op.into(),
        id: Some(1),
    };
    for (seq, t) in [(1, 0), (2, 599950), (3, 600000), (4, 1200001)] {
        log.append(
            start + Duration::from_millis(t),
            "A".into(),
            json!({"seq":seq}),
        )?;
    }
    assert_eq!(
        log.command(req("deleteFlight"), &armed)?.unwrap_err(),
        StatusCode::CONFLICT
    );
    log.finish()?;
    log.append(
        start + Duration::from_millis(1200051),
        "A".into(),
        json!({"seq":5}),
    )?;
    log.finish()?;
    let list = log.command(req("list"), &armed)?.unwrap();
    let rows = list["sessions"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_ne!(rows[0]["flight"], rows[1]["flight"]);
    assert_eq!(rows[1]["flight"], rows[3]["flight"]);
    assert_eq!(rows[1]["part"], 3);
    assert_eq!(rows[1]["offset"], 1200001);
    log.command(req("deleteFlight"), &armed)?.unwrap();
    assert_eq!(
        log.db
            .query_row("SELECT count(*) FROM sessions", [], |r| r.get::<_, i64>(0))?,
        1
    );
    Ok(())
}

#[test]
fn repair_built_frame_stride() -> Result<()> {
    let mut log = Log::open(":memory:", Default::default(), "test".into())?;
    let start = Instant::now();
    for (i, seq) in [1, 4, 9, 9, 14, 19].into_iter().enumerate() {
        log.append(start+Duration::from_millis(i as u64*52),"A".into(),json!({"seq":seq,"vehicleType":1,"role":1,"landed":i==0||i==5,"quantum":if (2..=3).contains(&i){4}else{1},"speed":50}))?;
    }
    log.finish()?;
    let meta = json!({"format":3,"ship":"A","stats":{"airborne":0},"token":"existing"});
    log.db
        .execute("UPDATE sessions SET meta=?", [seal(&meta)?])?;
    log.recalculate()?;
    log.recalculate()?;
    let saved = unseal(
        log.db
            .query_row("SELECT meta FROM sessions", [], |r| r.get(0))?,
    )?;
    assert_eq!(saved["token"], "existing");
    assert_eq!(saved["stats"]["airborne"], 156);
    assert_eq!(saved["stats"]["jumps"], 1);
    assert_eq!(saved["stats"]["takeoffs"], 1);
    assert_eq!(saved["stats"]["landings"], 1);
    Ok(())
}
