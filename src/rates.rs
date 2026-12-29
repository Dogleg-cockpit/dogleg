//! The game's frame rate the whole time it runs: on foot, in ships and in
//! menus. The telemetry sends about twenty readings a second. Twenty seconds of
//! them become one short line, with what the player was doing, where and on
//! which version of the game, so two years fit in a few megabytes.
use crate::{App, control::Access, earnings, pickup};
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
    collections::{BTreeMap, HashMap},
    fs,
    hash::Hash,
    io::Write,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicI64, AtomicU32, Ordering},
    },
};

/// How much time one line covers, unless something changes before.
const SPAN: i64 = 20_000;
/// Anything shorter says little, such as the moment between two places.
const LEAST: i64 = 3_000;
/// Longer without a reading and a new line begins.
const HOLE: i64 = 5_000;
const KEEP: i64 = 730 * 86_400_000;
/// Rates above this count as this.
const TOP: usize = 300;
/// The game renews its figures about once a second. Longer without a new one
/// and it is not known what time the next one stands for.
const FRESH: i64 = 2_500;
/// Figures needed on each side to compare them.
const SIDE: u32 = 4;
/// Seconds needed on each side before a cost is named.
const FAIR: u64 = 120;

/// What Dogleg reads off the screen.
#[derive(Clone, Copy)]
pub enum Look {
    Rocks,
    Storage,
    Refinery,
}
const LOOKS: [&str; 3] = ["Rock numbers", "Storage lists", "Refinery screen"];
static LOOKED: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static LAST: AtomicI64 = AtomicI64::new(0);
/// Called at each look at the screen.
pub fn looked(kind: Look) {
    LOOKED[kind as usize].fetch_add(1, Ordering::Relaxed);
    LAST.store(earnings::now(), Ordering::Relaxed);
}
/// How often the screen was looked at so far, and when last.
#[derive(Clone, Copy, Default)]
pub struct Eyes {
    count: [u32; 3],
    last: i64,
}
pub fn eyes() -> Eyes {
    Eyes { count: std::array::from_fn(|i| LOOKED[i].load(Ordering::Relaxed)), last: LAST.load(Ordering::Relaxed) }
}

fn blank(s: &String) -> bool {
    s.is_empty()
}
/// What stays the same over a line. A part that is not known is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
struct Scene {
    #[serde(skip_serializing_if = "blank")]
    build: String,
    doing: String,
    #[serde(skip_serializing_if = "blank")]
    ship: String,
    #[serde(skip_serializing_if = "blank")]
    place: String,
    #[serde(skip_serializing_if = "blank")]
    system: String,
}
impl Scene {
    fn of(d: &Value, status: &str, build: &str) -> Option<Self> {
        let seated = status == "Connected";
        let doing = match status {
            "Menu" | "Loading" | "On foot" | "EVA" => status,
            "No vehicle" => "In a seat",
            _ if !seated => return None,
            _ if d["jumpState"] == 4 => "Quantum travel",
            _ if d["landed"] == true => "Landed",
            _ if d["vehicleType"] == 1 => "Flying",
            _ if matches!(d["vehicleType"].as_i64(), Some(2 | 3)) => "Driving",
            _ => "In a seat",
        };
        let ship = if seated { d["ship"].as_str().unwrap_or_default() } else { "" };
        let at = if idle(doing) { None } else { pickup::here(d) };
        let (name, system) = at.map(|p| (p.name, p.system)).unwrap_or_default();
        Some(Self {
            build: build.into(),
            doing: doing.into(),
            ship: ship.into(),
            place: name.unwrap_or_default(),
            system: system.unwrap_or_default(),
        })
    }
    fn at(&self) -> String {
        match (self.place.as_str(), self.system.as_str()) {
            ("", "") => String::new(),
            ("", s) => format!("Open space, {s}"),
            (p, "") => p.into(),
            (p, s) => format!("{p}, {s}"),
        }
    }
}
/// Menus and loading screens say nothing about play.
fn idle(doing: &str) -> bool {
    matches!(doing, "Menu" | "Loading")
}
/// A few seconds of play. A zero is a reading the game did not send.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    at: i64,
    secs: u32,
    fps: f32,
    /// The slowest whole second.
    low: f32,
    server: f32,
    ping: f32,
    /// What the graphics card and the processor needed for one picture, in ms.
    gpu: f32,
    cpu: f32,
    looks: [u32; 3],
    /// The PC's work on one picture in seconds with a look at the screen and in
    /// those without, in ms.
    beside: Option<(f32, f32)>,
    scene: u32,
}
impl Point {
    fn line(&self, from: i64) -> String {
        let r = |n: f32| (f64::from(n) * 10.).round() / 10.;
        let mut line = json!([(self.at - from) / 1000, self.secs, r(self.fps), r(self.low), r(self.server), r(self.ping), r(self.gpu), r(self.cpu)]);
        if self.looks != [0; 3] {
            line.as_array_mut().unwrap().push(json!(self.looks));
            if let Some((near, rest)) = self.beside.map(|(a, b)| (f64::from(a), f64::from(b))) {
                line.as_array_mut().unwrap().push(json!([(near * 100.).round() / 100., (rest * 100.).round() / 100.]));
            }
        }
        line.to_string()
    }
    fn read(v: &Value, from: i64, scene: u32) -> Option<Self> {
        let n = |i: usize| v[i].as_f64().map(|n| n as f32);
        Some(Self {
            at: from + v[0].as_i64()? * 1000,
            secs: u32::try_from(v[1].as_i64()?).ok()?,
            fps: n(2)?,
            low: n(3)?,
            server: n(4)?,
            ping: n(5)?,
            gpu: n(6)?,
            cpu: n(7)?,
            looks: std::array::from_fn(|i| v[8][i].as_u64().unwrap_or(0) as u32),
            beside: v[9][0].as_f64().zip(v[9][1].as_f64()).map(|(a, b)| (a as f32, b as f32)),
            scene,
        })
    }
}
#[derive(Clone, Copy, Default)]
struct Mean {
    sum: f64,
    n: u32,
}
impl Mean {
    fn add(&mut self, v: Option<f64>) {
        if let Some(v) = v.filter(|v| v.is_finite() && *v > 0.) {
            self.sum += v;
            self.n += 1;
        }
    }
    fn get(&self) -> f32 {
        if self.n == 0 { 0. } else { (self.sum / f64::from(self.n)) as f32 }
    }
}
struct Open {
    scene: Scene,
    from: i64,
    last: i64,
    seconds: Vec<Mean>,
    /// Client and server rate, ping and the time of card and processor.
    all: [Mean; 5],
    near: Mean,
    rest: Mean,
    looks: [u32; 3],
    /// The last two work times the game sent, and when it renewed them.
    work: ([f64; 2], i64),
}
/// Turns single readings into points.
#[derive(Default)]
struct Gather {
    open: Option<Open>,
}
impl Gather {
    fn close(&mut self) -> Option<(Scene, Point)> {
        let o = self.open.take()?;
        let long = o.last - o.from;
        if long < LEAST {
            return None;
        }
        // The last second is cut short by whatever ended the line.
        let whole = (long / 1000) as usize;
        let low = o.seconds.iter().take(whole).filter(|s| s.n > 0).map(Mean::get).reduce(f32::min)?;
        let [fps, server, ping, gpu, cpu] = o.all.map(|m| m.get());
        let beside = (o.near.n >= SIDE && o.rest.n >= SIDE).then(|| (o.near.get(), o.rest.get()));
        let secs = (long + 500) / 1000;
        Some((o.scene, Point { at: o.from, secs: secs as u32, fps, low, server, ping, gpu, cpu, looks: o.looks, beside, scene: 0 }))
    }
    /// Takes one reading, and gives the line that ended with it.
    fn add(&mut self, scene: Scene, d: &Value, at: i64, eyes: Eyes, before: Eyes) -> Option<(Scene, Point)> {
        let fps = d["fps"].as_f64().filter(|f| f.is_finite() && *f > 0.)?;
        let ends = |o: &Open| o.scene != scene || at - o.from >= SPAN || at - o.last > HOLE || at < o.last;
        let done = if self.open.as_ref().is_some_and(ends) { self.close() } else { None };
        let o = self.open.get_or_insert_with(|| Open {
            scene,
            from: at,
            last: at,
            seconds: vec![],
            all: Default::default(),
            near: Default::default(),
            rest: Default::default(),
            looks: [0; 3],
            work: ([0.; 2], 0),
        });
        o.last = at;
        let second = ((at - o.from) / 1000) as usize;
        if o.seconds.len() <= second {
            o.seconds.resize(second + 1, Mean::default());
        }
        o.seconds[second].add(Some(fps));
        for (mean, key) in o.all.iter_mut().zip(["fps", "server", "ping", "gpuMs", "cpuMs"]) {
            mean.add(d[key].as_f64());
        }
        for (i, n) in o.looks.iter_mut().enumerate() {
            *n += eyes.count[i].wrapping_sub(before.count[i]);
        }
        // These two are averages since the game last renewed them, so a new one
        // stands for just the second before it. Its rate is smoothed over more.
        let work = ["gpuMs", "cpuMs"].map(|k| d[k].as_f64().unwrap_or(0.));
        if work != o.work.0 {
            let since = o.work.1;
            if since > 0 && at - since <= FRESH {
                let near = (since..at).contains(&eyes.last);
                if near { &mut o.near } else { &mut o.rest }.add(Some(work[0].max(work[1])));
            }
            o.work = (work, at);
        }
        done
    }
}
#[derive(Default)]
struct Inner {
    scenes: Vec<Scene>,
    known: HashMap<Scene, u32>,
    /// Oldest first.
    points: Vec<Point>,
    gather: Gather,
    eyes: Eyes,
    build: String,
    /// The last reading, for a look at the version after a pause.
    last: i64,
    /// The scene named last in the file, and the time its lines count from.
    written: Option<(u32, i64)>,
}
impl Inner {
    fn scene(&mut self, s: Scene) -> u32 {
        if let Some(n) = self.known.get(&s) {
            return *n;
        }
        let n = self.scenes.len() as u32;
        self.scenes.push(s.clone());
        self.known.insert(s, n);
        n
    }
    /// The text that adds a point to the file.
    fn text(&mut self, p: &Point) -> String {
        let head = match self.written {
            Some((scene, from)) if scene == p.scene && p.at >= from => String::new(),
            _ => {
                self.written = Some((p.scene, p.at));
                format!("{}\n", json!({"t":p.at,"scene":self.scenes[p.scene as usize]}))
            }
        };
        format!("{head}{}\n", p.line(self.written.map_or(p.at, |w| w.1)))
    }
    fn read(&mut self, text: &str) {
        // Lines after a damaged heading belong to a scene nobody knows.
        let mut head: Option<(i64, u32)> = None;
        for line in text.lines() {
            match serde_json::from_str::<Value>(line) {
                Ok(v) if v.is_array() => {
                    if let Some((from, scene)) = head {
                        self.points.extend(Point::read(&v, from, scene));
                    }
                }
                Ok(v) => {
                    let scene = serde_json::from_value(v["scene"].clone()).ok();
                    head = v["t"].as_i64().zip(scene).map(|(t, s)| (t, self.scene(s)));
                }
                // The end of a line that a stop cut off.
                Err(_) if line.starts_with('[') => {}
                Err(_) => head = None,
            }
        }
        self.points.sort_by_key(|p| p.at);
    }
}
pub struct Rates {
    path: Option<PathBuf>,
    manifest: Option<PathBuf>,
    inner: Mutex<Inner>,
}
/// The version the game shows, and the id it is known by in recordings.
fn version(manifest: &PathBuf) -> Option<(String, String)> {
    let v: Value = serde_json::from_slice(&fs::read(manifest).ok()?).ok()?;
    let text = |k: &str| v["Data"][k].as_str().map(str::to_owned);
    Some((text("Version")?, text("BuildId").unwrap_or_default()))
}
impl Rates {
    /// Made-up play for the simulator.
    pub fn sample() -> Self {
        let mut inner = Inner { build: "5.0.205.1".into(), ..Default::default() };
        let now = earnings::now();
        for day in 0..12i64 {
            let build = if day < 7 { "5.0.204.1" } else { "5.0.205.1" };
            let from = now - (12 - day) * 86_400_000;
            let scenes = [
                ("Menu", "", "", "", 90., 6),
                ("On foot", "", "Levski", "Nyx", 48., 60),
                ("Landed", "Demo Prospector", "Levski", "Nyx", 55., 20),
                ("Quantum travel", "Demo Prospector", "", "Nyx", 88., 12),
                ("Flying", "Demo Prospector", "Aaron Halo", "Stanton", 82., 90),
                ("Flying", "Demo Clipper", "ARC-L1", "Stanton", 71., 45),
                ("On foot", "", "ARC-L1", "Stanton", 60., 40),
            ];
            let mut at = from;
            for (n, (doing, ship, place, system, base, many)) in scenes.into_iter().enumerate() {
                let text = String::from;
                let scene = inner.scene(Scene { build: text(build), doing: text(doing), ship: text(ship), place: text(place), system: text(system) });
                for i in 0..many {
                    let sway = ((i as f32 * 0.7 + day as f32).sin()) * 5.;
                    let slower = if day < 7 { 0. } else { 9. };
                    let fps = base + sway - slower;
                    let reads = n == 4 && i % 3 == 0;
                    inner.points.push(Point {
                        at,
                        secs: 20,
                        fps: if reads { fps - 4. } else { fps },
                        low: fps * 0.7,
                        server: 30. - (i % 5) as f32,
                        ping: 40.,
                        gpu: 9.5,
                        cpu: 12.5,
                        looks: [if reads { 60 } else { 0 }, 0, 0],
                        beside: None,
                        scene,
                    });
                    at += SPAN;
                }
            }
        }
        Self { path: None, manifest: None, inner: Mutex::new(inner) }
    }
    pub fn open(path: &str, manifest: &str) -> Self {
        let path = PathBuf::from(path);
        let mut inner = Inner::default();
        if let Some(bytes) = crate::store::read(&path) {
            inner.read(&String::from_utf8_lossy(&bytes));
            let from = earnings::now() - KEEP;
            let torn = bytes.last().is_some_and(|b| *b != b'\n');
            if torn || inner.points.first().is_some_and(|p| p.at < from) {
                inner.points.retain(|p| p.at >= from);
                let text: String = std::mem::take(&mut inner.points)
                    .into_iter()
                    .map(|p| {
                        let line = inner.text(&p);
                        inner.points.push(p);
                        line
                    })
                    .collect();
                if let Err(e) = crate::store::put(&path, text) {
                    tracing::warn!(error=%e, "Frame rates not trimmed");
                }
            }
        }
        // The first new line names its scene itself.
        inner.written = None;
        Self { path: Some(path), manifest: Some(manifest.into()), inner: Mutex::new(inner) }
    }
    fn save(&self, text: &str) {
        let Some(path) = self.path.as_ref().filter(|_| !text.is_empty()) else {
            return;
        };
        let file = fs::OpenOptions::new().create(true).append(true).open(path);
        if let Err(e) = file.and_then(|mut f| f.write_all(text.as_bytes())) {
            tracing::warn!(error=%e, "Frame rate not saved");
        }
    }
    fn keep(&self, inner: &mut Inner, done: Option<(Scene, Point)>) {
        if let Some((scene, mut p)) = done {
            p.scene = inner.scene(scene);
            let text = inner.text(&p);
            inner.points.push(p);
            self.save(&text);
        }
    }
    /// One reading of the telemetry.
    pub fn observe(&self, d: &Value, status: &str, at: i64, eyes: Eyes) {
        let inner = &mut *self.inner.lock().unwrap();
        if at - inner.last > 60_000
            && let Some((name, _)) = self.manifest.as_ref().and_then(version)
        {
            // The game may have been updated in between.
            inner.build = name;
        }
        inner.last = at;
        let before = std::mem::replace(&mut inner.eyes, eyes);
        let Some(scene) = Scene::of(d, status, &inner.build) else {
            return;
        };
        let done = inner.gather.add(scene, d, at, eyes, before);
        self.keep(inner, done);
    }
    /// The game or its link is gone.
    pub fn end(&self) {
        let inner = &mut *self.inner.lock().unwrap();
        let done = inner.gather.close();
        self.keep(inner, done);
    }
    /// Flights recorded before this history knew anything, once.
    fn fill(&self, flights: impl Iterator<Item = crate::recorder::Past>, last: i64) {
        let build = self.manifest.as_ref().and_then(version);
        let mut found = vec![];
        for f in flights {
            let name = match &build {
                Some((name, id)) if !id.is_empty() && f.build.contains(id.as_str()) => name.clone(),
                _ => f.build.rsplit(' ').next().unwrap_or_default().chars().take(8).collect(),
            };
            let mut gather = Gather::default();
            for s in &f.samples {
                let Some(t) = s["t"].as_i64() else { continue };
                let mut d = s.clone();
                (d["ship"], d["jumpState"]) = (json!(f.ship), s["quantum"].clone());
                let Some(scene) = Scene::of(&d, "Connected", &name) else { continue };
                found.extend(gather.add(scene, &d, f.start + t, Eyes::default(), Eyes::default()));
            }
            found.extend(gather.close());
        }
        let inner = &mut *self.inner.lock().unwrap();
        // Nothing twice: from the first line of its own on, this history is whole.
        let own = inner.points.iter().map(|p| p.at).find(|at| *at > last).unwrap_or(i64::MAX);
        found.retain(|(_, p)| p.at > last && p.at < own);
        if found.is_empty() {
            return;
        }
        let mut text = String::new();
        for (scene, mut p) in found {
            p.scene = inner.scene(scene);
            text += &inner.text(&p);
            inner.points.push(p);
        }
        inner.written = None;
        inner.points.sort_by_key(|p| p.at);
        self.save(&text);
    }
}
pub fn start(app: Arc<App>) {
    let rates = app.feed.rates.clone();
    if rates.path.is_none() {
        return;
    }
    let (last, until) = (rates.inner.lock().unwrap().points.last().map_or(0, |p| p.at), earnings::now());
    // The recorder keeps a day. Older flights than the last line are here.
    std::thread::spawn(move || match crate::recorder::past(".local/recorder-live.sqlite3", last, until) {
        Ok(flights) => rates.fill(flights, last),
        Err(e) => tracing::warn!(error=%e, "Recorded flights not read for frame rates"),
    });
}

/// Sums over many points. Each counts by its seconds.
struct Sum {
    secs: u64,
    fps: Vec<u32>,
    low: Vec<u32>,
    /// Server, ping, graphics card and processor, each with its seconds.
    more: [(f64, u64); 4],
    looked: u64,
    from: i64,
    to: i64,
}
impl Default for Sum {
    fn default() -> Self {
        Self { secs: 0, fps: vec![0; TOP + 1], low: vec![0; TOP + 1], more: Default::default(), looked: 0, from: i64::MAX, to: 0 }
    }
}
impl Sum {
    fn add(&mut self, p: &Point) {
        let secs = u64::from(p.secs);
        self.secs += secs;
        self.fps[(p.fps.round() as usize).min(TOP)] += p.secs;
        self.low[(p.low.round() as usize).min(TOP)] += p.secs;
        for (sum, n) in self.more.iter_mut().zip([p.server, p.ping, p.gpu, p.cpu]) {
            if n > 0. {
                *sum = (sum.0 + f64::from(n) * secs as f64, sum.1 + secs);
            }
        }
        if p.looks != [0; 3] {
            self.looked += secs;
        }
        self.from = self.from.min(p.at);
        self.to = self.to.max(p.at + i64::from(p.secs) * 1000);
    }
    /// The rate that this share of the time was at or under.
    fn rank(&self, list: &[u32], share: f64) -> usize {
        let want = (self.secs as f64 * share).ceil().max(1.) as u64;
        let mut seen = 0;
        list.iter()
            .position(|n| {
                seen += u64::from(*n);
                seen >= want
            })
            .unwrap_or(0)
    }
    fn view(&self, name: &str) -> Value {
        let more = self.more.map(|(sum, n)| (n > 0).then(|| (sum / n as f64 * 10.).round() / 10.));
        json!({"name":name,"from":self.from,"to":self.to,"secs":self.secs,"looked":self.looked,
            // The middle of the time, and the worst tenth of the slowest seconds.
            "fps":self.rank(&self.fps, 0.5),"low":self.rank(&self.low, 0.1),
            "server":more[0],"ping":more[1],"gpu":more[2],"cpu":more[3]})
    }
}
/// What each kind of look at the screen cost.
///
/// A look every few seconds is weighed within the same twenty seconds: the PC's
/// work on a picture in seconds with a look against the others, as the rate it
/// would allow. Looks without a pause have no other seconds, so there
/// lines with them stand against lines without, in the same session, ship and
/// place and doing the same. Neither proves a cause.
fn costs(points: &[(&Point, i64)]) -> Vec<Value> {
    let mean = |sum: f64, n: u64| (sum / n.max(1) as f64 * 10.).round() / 10.;
    LOOKS
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let only = |p: &Point| p.looks[k] > 0 && p.looks.iter().filter(|n| **n > 0).count() == 1;
            let secs: u64 = points.iter().filter(|(p, _)| p.looks[k] > 0).map(|(p, _)| u64::from(p.secs)).sum();
            let (mut with, mut without, mut basis) = (0., 0., 0);
            for (p, _) in points.iter().filter(|(p, _)| only(p)) {
                if let Some((near, rest)) = p.beside {
                    let n = u64::from(p.secs);
                    with += 1000. / f64::from(near) * n as f64;
                    without += 1000. / f64::from(rest) * n as f64;
                    basis += n;
                }
            }
            let mut how = "beside";
            if basis < FAIR {
                (with, without, basis, how) = (0., 0., 0, "alike");
                let mut alike: BTreeMap<(i64, u32), [(f64, u64); 2]> = BTreeMap::new();
                for (p, session) in points {
                    let side = if only(p) { 0 } else if p.looks == [0; 3] { 1 } else { continue };
                    let sum = &mut alike.entry((*session, p.scene)).or_default()[side];
                    *sum = (sum.0 + f64::from(p.fps) * f64::from(p.secs), sum.1 + u64::from(p.secs));
                }
                for [a, b] in alike.into_values() {
                    let n = a.1.min(b.1);
                    if n > 0 {
                        with += a.0 / a.1 as f64 * n as f64;
                        without += b.0 / b.1 as f64 * n as f64;
                        basis += n;
                    }
                }
            }
            let fair = basis >= FAIR;
            json!({"name":name,"secs":secs,"how":how,"basis":basis,
                "with":fair.then(|| mean(with, basis)),"without":fair.then(|| mean(without, basis))})
        })
        .collect()
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Ask {
    seen: Option<String>,
    /// Days back. None is all of it.
    days: Option<i64>,
    doing: String,
    ship: String,
    place: String,
    /// The session to show in full, by its start.
    session: Option<i64>,
}
impl Inner {
    fn view(&self, ask: &Ask, now: i64) -> Value {
        let from = ask.days.map_or(0, |d| now - d.clamp(1, 3650) * 86_400_000);
        let places: Vec<String> = self.scenes.iter().map(Scene::at).collect();
        // A session ends with a long pause, or when the game is another one.
        let mut session = 0;
        let mut last: Option<&Point> = None;
        let mut all: Vec<(&Point, i64)> = vec![];
        for p in &self.points {
            let same = |l: &Point| {
                p.at - l.at - i64::from(l.secs) * 1000 <= earnings::BREAK
                    && self.scenes[l.scene as usize].build == self.scenes[p.scene as usize].build
            };
            if !last.is_some_and(same) {
                session = p.at;
            }
            last = Some(p);
            // By the session, so a period never starts in the middle of one.
            if session >= from {
                all.push((p, session));
            }
        }
        let fits = |p: &Point, skip: usize| {
            let s = &self.scenes[p.scene as usize];
            (skip == 0 || if ask.doing.is_empty() { !idle(&s.doing) } else { s.doing == ask.doing })
                && (skip == 1 || ask.ship.is_empty() || s.ship == ask.ship)
                && (skip == 2 || ask.place.is_empty() || places[p.scene as usize] == ask.place)
        };
        // Each list on the left counts what the other two leave.
        let mut lists: [BTreeMap<&str, u64>; 3] = Default::default();
        let mut every = [0; 3];
        let mut groups: [BTreeMap<&str, Sum>; 4] = Default::default();
        let mut sessions: BTreeMap<i64, Sum> = BTreeMap::new();
        let mut total = Sum::default();
        for (p, session) in &all {
            let s = &self.scenes[p.scene as usize];
            let at = places[p.scene as usize].as_str();
            for (i, key) in [s.doing.as_str(), s.ship.as_str(), at].into_iter().enumerate() {
                if !fits(p, i) {
                    continue;
                }
                if !key.is_empty() {
                    *lists[i].entry(key).or_default() += u64::from(p.secs);
                }
                if i > 0 || !idle(key) {
                    every[i] += u64::from(p.secs);
                }
            }
            if !fits(p, 3) {
                continue;
            }
            total.add(p);
            sessions.entry(*session).or_default().add(p);
            for (group, key) in groups.iter_mut().zip([s.build.as_str(), s.ship.as_str(), at, s.doing.as_str()]) {
                if !key.is_empty() {
                    group.entry(key).or_default().add(p);
                }
            }
        }
        let build = |at: i64| {
            let i = self.points.partition_point(|p| p.at < at);
            self.points.get(i).map_or("", |p| self.scenes[p.scene as usize].build.as_str())
        };
        let rows = |g: &BTreeMap<&str, Sum>| g.iter().map(|(name, s)| s.view(name)).collect::<Vec<_>>();
        let list = |l: &BTreeMap<&str, u64>| l.iter().map(|(name, secs)| json!({"name":name,"secs":secs})).collect::<Vec<_>>();
        let sessions: Vec<Value> = sessions
            .iter()
            .map(|(at, s)| {
                let mut row = s.view(build(*at));
                row["at"] = json!(at);
                row
            })
            .collect();
        let picked = ask.session.map(|id| {
            let mut parts: BTreeMap<u32, Sum> = BTreeMap::new();
            let mut line = vec![];
            for (p, _) in all.iter().filter(|(p, s)| *s == id && fits(p, 3)) {
                parts.entry(p.scene).or_default().add(p);
                line.push(json!([p.at, p.secs, p.fps.round(), p.low.round(), u8::from(p.looks != [0; 3])]));
            }
            let parts: Vec<Value> = parts
                .iter()
                .map(|(n, s)| {
                    let scene = &self.scenes[*n as usize];
                    let mut row = s.view(&scene.doing);
                    (row["ship"], row["place"]) = (json!(scene.ship), json!(places[*n as usize]));
                    row
                })
                .collect();
            json!({"at":id,"line":line,"parts":parts})
        });
        json!({
            "since":self.points.first().map(|p| p.at),
            "total":(total.secs > 0).then(|| total.view("")),
            "sessions":sessions,"patches":rows(&groups[0]),"ships":rows(&groups[1]),
            "places":rows(&groups[2]),"doings":rows(&groups[3]),
            "lists":{"doing":list(&lists[0]),"ship":list(&lists[1]),"place":list(&lists[2])},
            "every":{"doing":every[0],"ship":every[1],"place":every[2]},
            "costs":costs(&all),"picked":picked
        })
    }
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(ask): Query<Ask>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let work = move || {
        let mut view = app.feed.rates.inner.lock().unwrap().view(&ask, earnings::now());
        // The game's own averages reach further back. They mix in menus and
        // loading, so they stay apart from the rest.
        view["older"] = json!(crate::past::levels(&app.runs.events().0));
        let mark = crate::fixed::mark(&view);
        if ask.seen.as_deref() == Some(&mark) {
            return StatusCode::NO_CONTENT.into_response();
        }
        view["mark"] = mark.into();
        Json(view).into_response()
    };
    tokio::task::spawn_blocking(work).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rates(name: &str) -> (Rates, PathBuf) {
        let path = std::env::temp_dir().join(format!("dogleg-rates-{name}-{}.jsonl", rand::random::<u64>()));
        (Rates::open(path.to_str().unwrap(), "no such file"), path)
    }
    fn view(r: &Rates, ask: Ask) -> Value {
        r.inner.lock().unwrap().view(&ask, earnings::now())
    }
    /// Seconds of play at a rate, twenty readings each.
    fn play(r: &Rates, from: i64, secs: i64, status: &str, d: Value, fps: impl Fn(i64) -> f64) {
        for i in 0..secs * 20 {
            let mut d = d.clone();
            d["fps"] = json!(fps(i / 20));
            r.observe(&d, status, from + i * 50, Eyes::default());
        }
    }
    #[test]
    fn a_line_for_every_twenty_seconds() {
        let (r, path) = rates("line");
        let t = earnings::now() - 3_600_000;
        // One slow second in the first line.
        play(&r, t, 45, "On foot", json!({"movement":"On foot","location":"Nyx System / Delamar / Levski","server":30}), |s| if s == 5 { 20. } else { 60. });
        // The game does not say: a gap, not a zero.
        play(&r, t + 45_000, 30, "On foot", json!({"movement":"On foot"}), |_| 0.);
        play(&r, t + 75_000, 20, "Connected", json!({"ship":"Prospector","vehicleType":1,"landed":false,"location":"Nyx System"}), |_| 90.);
        play(&r, t + 95_000, 10, "Menu", json!({}), |_| 120.);
        r.end();
        let seen: Vec<_> = r.inner.lock().unwrap().points.iter().map(|p| (p.secs, p.fps.round() as i64, p.low.round() as i64)).collect();
        assert_eq!(seen, [(20, 58, 20), (20, 60, 60), (5, 60, 60), (20, 90, 90), (10, 120, 120)]);
        // A new start reads the same, also after a line that was cut off.
        let whole = view(&r, Ask::default());
        let size = fs::metadata(&path).unwrap().len();
        assert!(size < 700, "{size}");
        fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"[99,20,6").unwrap();
        let again = Rates::open(path.to_str().unwrap(), "no such file");
        assert_eq!(view(&again, Ask::default()), whole);
        play(&again, t + 200_000, 20, "EVA", json!({"movement":"EVA"}), |_| 70.);
        again.end();
        let third = Rates::open(path.to_str().unwrap(), "no such file");
        assert_eq!(third.inner.lock().unwrap().points.len(), 6);
        // Menus only count when asked for.
        assert_eq!(whole["total"]["secs"], 65);
        assert_eq!(whole["total"]["fps"], 60);
        assert_eq!(whole["every"], json!({"doing":65,"ship":65,"place":65}));
        assert_eq!(whole["places"][0]["name"], "Levski, Nyx");
        assert_eq!(whole["places"][1]["name"], "Open space, Nyx");
        assert_eq!(whole["sessions"].as_array().unwrap().len(), 1);
        let menu = view(&r, Ask { doing: "Menu".into(), ..Default::default() });
        assert_eq!((&menu["total"]["fps"], &menu["total"]["secs"]), (&json!(120), &json!(10)));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn sessions_and_old_lines() {
        let (r, path) = rates("old");
        let now = earnings::now();
        let d = || json!({"movement":"On foot"});
        play(&r, now - KEEP - 86_400_000, 20, "On foot", d(), |_| 30.);
        play(&r, now - 40 * 86_400_000, 20, "On foot", d(), |_| 40.);
        play(&r, now - 86_400_000, 40, "On foot", d(), |_| 50.);
        play(&r, now - 86_400_000 + 20 * 60_000, 20, "On foot", d(), |_| 50.);
        r.end();
        assert_eq!(view(&r, Ask::default())["sessions"].as_array().unwrap().len(), 3);
        let r = Rates::open(path.to_str().unwrap(), "no such file");
        assert_eq!(view(&r, Ask::default())["sessions"].as_array().unwrap().len(), 2);
        let month = view(&r, Ask { days: Some(30), ..Default::default() });
        assert_eq!(month["sessions"][0]["secs"], 60);
        let id = month["sessions"][0]["at"].as_i64();
        let one = view(&r, Ask { session: id, ..Default::default() });
        assert_eq!(one["picked"]["line"].as_array().unwrap().len(), 3);
        // Two years fit in a few megabytes.
        let per = fs::metadata(&path).unwrap().len() / 4;
        assert!(per < 120, "{per}");
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn what_a_look_costs() {
        let (r, path) = rates("looks");
        let t = earnings::now() - 3_600_000;
        let d = json!({"movement":"On foot","location":"Nyx System / Delamar / Levski"});
        let mut eyes = Eyes::default();
        // A look every two and a half seconds. The game's own rate is too smooth
        // to show it. The work on a picture shows it a second later.
        for i in 0..200 * 20i64 {
            let at = t + i * 50;
            if i % 50 == 0 {
                eyes.count[2] += 1;
                eyes.last = at;
            }
            let mut d = d.clone();
            d["fps"] = json!(60);
            let second = i / 20;
            let looked = second > 0 && (0..20).any(|j| ((second - 1) * 20 + j) % 50 == 0);
            // Never quite the same twice.
            d["cpuMs"] = json!(if looked { 12.5 } else { 10. } + second as f64 * 1e-6);
            r.observe(&d, "On foot", at, eyes);
        }
        // Rocks are read without a pause, so whole lines stand side by side.
        let d = json!({"ship":"Prospector","vehicleType":1,"landed":false});
        for i in 0..400 * 20i64 {
            let at = t + 200_000 + i * 50;
            let on = i >= 200 * 20;
            if on && i % 3 == 0 {
                eyes.count[0] += 1;
                eyes.last = at;
            }
            let mut d = d.clone();
            d["fps"] = json!(if on { 77 } else { 80 });
            r.observe(&d, "Connected", at, eyes);
        }
        r.end();
        let costs = view(&r, Ask::default())["costs"].clone();
        assert_eq!((&costs[2]["how"], &costs[2]["with"], &costs[2]["without"]), (&json!("beside"), &json!(80.0), &json!(100.0)));
        assert_eq!((&costs[0]["how"], &costs[0]["with"], &costs[0]["without"]), (&json!("alike"), &json!(77.0), &json!(80.0)));
        assert!(costs[1]["with"].is_null() && costs[1]["secs"] == 0);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn recorded_flights_fill_the_start() {
        let (r, path) = rates("fill");
        let now = earnings::now();
        play(&r, now - 1_800_000, 20, "On foot", json!({"movement":"On foot"}), |_| 50.);
        r.end();
        let flight = |start: i64| crate::recorder::Past {
            start,
            ship: "Prospector".into(),
            build: "sc-alpha-5.0.0 · 90fb2cbd-25f7".into(),
            samples: (0..800).map(|i| json!({"t":i * 50,"fps":75,"vehicleType":1,"landed":i < 400})).collect(),
        };
        // The second one is in the history already.
        let flights = || vec![flight(now - 7_200_000), flight(now - 900_000)].into_iter();
        r.fill(flights(), 0);
        let v = view(&r, Ask::default());
        assert_eq!(v["ships"][0]["secs"], 40);
        assert_eq!(v["doings"].as_array().unwrap().len(), 3);
        assert_eq!(v["patches"][0]["name"], "90fb2cbd");
        // The next start finds nothing left to add.
        let r = Rates::open(path.to_str().unwrap(), "no such file");
        let last = r.inner.lock().unwrap().points.last().unwrap().at;
        r.fill(flights().filter(|f| f.start > last && f.start < last), last);
        assert_eq!(view(&r, Ask::default()), v);
        fs::remove_file(path).unwrap();
    }
}
