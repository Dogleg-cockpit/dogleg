//! Where the player was when a contract was accepted. The game's log does not
//! say so by itself. It names a place when the player opens an inventory there
//! or plots a route from it, and it says when a jump ends, so the place comes
//! from what stands closest before and after. Where that leaves more than one
//! answer there is none. While the game runs, its telemetry names the place
//! outright, and that is kept.
use crate::{inventory, runs::Ev};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
};

const MINUTE: i64 = 60_000;
/// An inventory opened this shortly before means the player was still there.
const FRESH: i64 = 2 * MINUTE;
/// A name on one side only says nothing about a time further away than this.
const REACH: i64 = 15 * MINUTE;
/// A contract is met with telemetry this long after it was accepted.
const LATE: i64 = 12_000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    /// At the place itself.
    In,
    /// There or close by. The log does not tell which.
    Near,
    /// A route was plotted there before, so perhaps already on the way.
    Route,
    /// At no named place.
    Space,
    /// Only the system is known.
    System,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub how: How,
    /// None in open space, or where only the system is known.
    pub name: Option<String>,
    /// The planet or moon it is on.
    pub body: Option<String>,
    pub system: Option<String>,
}
/// A place as the log or the telemetry names it. No name is open space.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub name: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub system: Option<String>,
}
const STANTON: [&str; 26] = [
    "Hurston", "Crusader", "ArcCorp", "microTech", "Arial", "Aberdeen", "Magda", "Ita", "Cellin", "Daymar", "Yela",
    "Lyria", "Wala", "Calliope", "Clio", "Euterpe", "Baijini Point", "Everus Harbor", "Seraphim Station",
    "Port Tressler", "Area18", "Lorville", "Orison", "New Babbage", "GrimHEX", "Aaron Halo",
];
const PYRO: [&str; 20] = [
    "Pyro I", "Monox", "Bloom", "Pyro IV", "Pyro V", "Terminus", "Ignis", "Vatra", "Adir", "Fairo", "Fuego", "Vuur",
    "Orbituary", "Ruin Station", "Checkmate", "Starlight Service Station", "Gaslight", "Rod's Fuel 'N Supplies",
    "Rat's Nest", "Endgame",
];
/// Planets and moons. A name of one never says that the player stood inside.
fn world(name: &str) -> bool {
    STANTON[..16].contains(&name) || PYRO[..12].contains(&name) || name.starts_with("Nyx ")
}
fn system(name: &str) -> Option<&'static str> {
    let point = |heads: &[&str]| heads.iter().any(|h| name.strip_prefix(h).is_some_and(|r| r.starts_with("-L")));
    if STANTON.contains(&name) || point(&["HUR", "CRU", "ARC", "MIC"]) {
        Some("Stanton")
    } else if PYRO.contains(&name) || point(&["PYR1", "PYR2", "PYR3", "PYR4", "PYR5", "PYR6"]) {
        Some("Pyro")
    } else if name == "Levski" || ["Nyx ", "People's Service Station", "Keeger Belt"].iter().any(|h| name.starts_with(h)) {
        Some("Nyx")
    } else {
        // Two systems have a Stanton Gateway each.
        None
    }
}
/// "ARC-L1 Wide Forest Station" and "ARC L1" are both "ARC-L1".
fn short(name: &str) -> String {
    if name == "Grim HEX" {
        return "GrimHEX".into();
    }
    let b = name.as_bytes();
    let at = if name.starts_with("PYR") { 4 } else { 3 };
    if b.len() >= at + 3
        && b[..3].iter().all(u8::is_ascii_uppercase)
        && matches!(b[at], b'-' | b' ')
        && b[at + 1] == b'L'
        && b[at + 2].is_ascii_digit()
        && b.get(at + 3).is_none_or(|c| *c == b' ')
    {
        return format!("{}-{}", &name[..at], &name[at + 1..at + 3]);
    }
    name.into()
}
impl Spot {
    /// From the name a player sees, as in a route's start.
    pub fn shown(name: &str) -> Option<Self> {
        let name = name.trim();
        if name.is_empty() || name == "Error" || name.len() > 64 || name.chars().any(char::is_control) {
            return None;
        }
        let bare = name.strip_suffix(" System").unwrap_or(name);
        if ["Stanton", "Pyro", "Nyx"].contains(&bare) {
            return Some(Self { system: Some(bare.into()), ..Default::default() });
        }
        let name = short(name);
        let system = system(&name).map(str::to_owned);
        Some(Self { name, body: None, system })
    }
    /// From the name in the game's files, as in an inventory request.
    pub fn filed(raw: &str) -> Option<Self> {
        if raw.is_empty() || raw.len() > 96 || raw.starts_with("INVALID") || raw.chars().any(char::is_control) {
            return None;
        }
        // "location_ht_a_habitation_xl_hub_001 (Devera's Square)" has the name with it.
        if let Some((_, name)) = raw.strip_suffix(')').and_then(|r| r.split_once(" (")) {
            return Self::shown(name);
        }
        let of = |system: &str, name: &str| Some(Self { name: name.into(), body: None, system: Some(system.into()) });
        // The files call these two by other systems. Routes plotted there start
        // from the names below.
        if let Some(gate) = raw.strip_prefix("RR_JP_") {
            return match gate {
                "NyxCastra" => of("Nyx", "Stanton Gateway"),
                "StantonMagnus" => of("Stanton", "Nyx Gateway"),
                _ => ["Stanton", "Pyro", "Nyx"].iter().find_map(|s| of(s, &format!("{} Gateway", gate.strip_prefix(s)?))),
            };
        }
        match raw {
            "AsteroidClusterBase_Nyx_Social_Keeger_001" => return of("Nyx", "People's Service Station Alpha"),
            "AsteroidClusterBase_Nyx_Social_Keeger_004" => return of("Nyx", "People's Service Station Lambda"),
            _ if raw.starts_with("AsteroidClusterBase_Nyx_Social") => return of("Nyx", "People's Service Station"),
            _ => {}
        }
        let system = ["Stanton", "Pyro", "Nyx"].into_iter().find(|s| raw.starts_with(s) || raw.contains(&format!("_{s}")));
        let system = system.or_else(|| {
            let rest = raw.strip_prefix("RR_")?;
            if rest.starts_with('P') && rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
                return Some("Pyro");
            }
            ["ARC_", "CRU_", "HUR_", "MIC_"].iter().any(|p| rest.starts_with(p)).then_some("Stanton")
        });
        // The moon is in "Stanton2b", as "Outpost_PAF_Stanton2b_Attritus_1" has it.
        let code = raw.split('_').find(|w| w.len() == 9 && w.starts_with("Stanton"));
        let body = code.and_then(|c| {
            Some(match &c[7..] {
                "1a" => "Arial",
                "1b" => "Aberdeen",
                "1c" => "Magda",
                "1d" => "Ita",
                "2a" => "Cellin",
                "2b" => "Daymar",
                "2c" => "Yela",
                "3a" => "Lyria",
                "3b" => "Wala",
                "4a" => "Calliope",
                "4b" => "Clio",
                "4c" => "Euterpe",
                _ => return None,
            })
        });
        let plain = match code {
            Some(c) => raw.replace("Outpost_PAF_", "").replace(&format!("{c}_"), ""),
            None => raw.into(),
        };
        let name = short(&inventory::title(Some(&plain)));
        let system = system.or_else(|| self::system(&name)).map(str::to_owned);
        Some(Self { name, body: body.map(str::to_owned), system })
    }
    /// From the telemetry, outermost first: "Nyx System / Delamar / Levski".
    fn told(location: &str) -> Option<Self> {
        let parts: Vec<&str> = location.split(" / ").map(str::trim).filter(|p| !p.is_empty()).collect();
        let outer = Self::shown(parts.first()?)?;
        if parts.len() == 1 {
            return Some(outer);
        }
        let mut spot = Self::shown(parts[parts.len() - 1])?;
        spot.system = outer.system.or(spot.system);
        spot.body = parts[1..parts.len() - 1].iter().rev().find(|p| world(p)).map(|p| (*p).to_owned());
        Some(spot)
    }
    fn place(&self, how: How) -> Place {
        let how = match how {
            _ if self.name.is_empty() => How::Space,
            How::In if world(&self.name) => How::Near,
            how => how,
        };
        let name = (!self.name.is_empty()).then(|| self.name.clone());
        Place { how, name, body: self.body.clone(), system: self.system.clone() }
    }
}
/// The system whose law this is. The UEE's and none at all are in several.
pub fn law(name: &str) -> Option<&'static str> {
    match name {
        "ArcCorp" | "Crusader Industries" | "Hurston Dynamics" | "microTech" => Some("Stanton"),
        "People's Alliance" => Some("Nyx"),
        "Rough & Ready" => Some("Pyro"),
        _ => None,
    }
}
/// The system a server puts the player in, by the number the log gives when
/// joining. From 469 logins and the first place named after each.
pub fn region(id: &str) -> Option<&'static str> {
    match id {
        "562954248454145" => Some("Stanton"),
        "844429225164801" => Some("Pyro"),
        "1407379178586113" => Some("Nyx"),
        _ => None,
    }
}
/// The player may be anywhere in the system after this.
fn moved(e: &Ev) -> bool {
    matches!(e, Ev::Moved { .. } | Ev::Set { .. }) || gone(e)
}
/// The player may be in another system after this.
fn gone(e: &Ev) -> bool {
    matches!(e, Ev::On { .. } | Ev::Off { .. } | Ev::Dead { .. })
}
fn spot(e: &Ev) -> Option<(i64, &Spot, bool)> {
    match e {
        Ev::Spot { at, spot, inside } => Some((*at, spot, *inside)),
        _ => None,
    }
}
fn within(e: &Ev) -> Option<&str> {
    match e {
        Ev::Spot { spot, .. } => spot.system.as_deref(),
        Ev::Law { system, .. } => Some(system),
        _ => None,
    }
}
/// Where the player was at event `n`, of all events in order.
fn find(events: &[Ev], n: usize) -> Option<Place> {
    let at = events[n].at();
    let (past, next) = (events[..n].iter().rev(), events[n + 1..].iter());
    let before = past.clone().take_while(|e| !moved(e)).find_map(spot);
    let after = next.clone().take_while(|e| !moved(e)).find_map(spot);
    let named = |s: &Spot| !s.name.is_empty();
    let place = match (before, after) {
        (Some((_, b, x)), Some((_, a, y))) if named(b) && b.name == a.name => {
            // An inventory request knows more than a route's start.
            Some((if x { b } else { a }).place(if x || y { How::In } else { How::Near }))
        }
        (Some((_, b, false)), _) => Some(b.place(How::Route)),
        (Some((then, b, true)), Some((later, a, _))) if named(a) => {
            // From one place to another with no jump in the log.
            if at - then <= FRESH {
                Some(b.place(How::Near))
            } else if later - at <= FRESH {
                Some(a.place(How::Near))
            } else {
                None
            }
        }
        (Some((then, b, true)), _) if at - then <= FRESH => Some(b.place(How::In)),
        (Some((then, b, true)), _) if at - then <= REACH => Some(b.place(How::Near)),
        (None, Some((later, a, _))) if later - at <= REACH => Some(a.place(How::Near)),
        _ => None,
    };
    if place.as_ref().is_some_and(|p| p.system.is_some()) {
        return place;
    }
    // The system alone, when the names on both sides agree on it.
    let before = past.take_while(|e| !gone(e)).find_map(within);
    let after = next.take_while(|e| !gone(e)).find_map(within);
    let system = match (before, after) {
        (Some(b), Some(a)) if b != a => None,
        (b, a) => b.or(a),
    };
    match place {
        // A gateway goes by the system it leads to, and is never in that one.
        Some(mut p) => {
            let to = p.name.as_deref().and_then(|n| n.strip_suffix(" Gateway"));
            p.system = system.filter(|s| to != Some(*s)).map(str::to_owned);
            Some(p)
        }
        None => system.map(|s| Place { how: How::System, name: None, body: None, system: Some(s.into()) }),
    }
}
/// The place of every contract that was accepted, by mission. `events` are in
/// order. A contract announced again at a login keeps its first place.
pub fn places(events: &[Ev]) -> HashMap<String, Place> {
    let mut seen = HashSet::new();
    let mut out = HashMap::new();
    for (n, e) in events.iter().enumerate() {
        if let Ev::Took { id, .. } = e
            && seen.insert(id.as_str())
            && let Some(place) = find(events, n)
        {
            out.insert(id.clone(), place);
        }
    }
    out
}

/// What the telemetry said while contracts were accepted, by mission. The logs
/// can be read again and this cannot, so it is a record of its own.
pub struct Told {
    path: Option<String>,
    places: Mutex<Notes>,
}
/// When a contract was accepted, by the log, and where.
pub type Notes = BTreeMap<String, (i64, Place)>;
impl Told {
    pub fn open(mock: bool) -> Self {
        Self::at((!mock).then(|| ".local/pickups-live.json".to_owned()))
    }
    pub fn at(path: Option<String>) -> Self {
        let places = path.as_ref().map(crate::store::get).unwrap_or_default();
        Self { path, places: Mutex::new(places) }
    }
    pub fn all(&self) -> Notes {
        self.places.lock().unwrap().clone()
    }
    /// Keep the place for contracts accepted a moment ago. `frame` is what the
    /// displays show now. One that already has a place keeps it.
    pub fn note(&self, events: &[Ev], frame: &Value, now: i64) {
        // Newest last, so only the end of the log matters.
        let new = events.iter().rev().take_while(|e| now - e.at() <= LATE);
        let new: Vec<(&String, i64)> = new.filter_map(|e| if let Ev::Took { id, at, .. } = e { Some((id, *at)) } else { None }).collect();
        if new.is_empty() {
            return;
        }
        let Some(place) = here(&frame["data"]) else { return };
        let mut places = self.places.lock().unwrap();
        let had = places.len();
        for (id, at) in new {
            places.entry(id.clone()).or_insert_with(|| (at, place.clone()));
        }
        if let Some(path) = &self.path
            && places.len() > had
            && let Ok(text) = serde_json::to_vec(&*places)
            && let Err(e) = crate::store::put(path, text)
        {
            tracing::warn!(error=%e, "Pickup places not saved");
        }
    }
}
/// The place in one reading of the telemetry.
pub(crate) fn here(d: &Value) -> Option<Place> {
    let spot = Spot::told(d["location"].as_str()?)?;
    // Flying past a station is not being in it.
    let inside = d["landed"] == true || d["movement"] == "On foot";
    Some(spot.place(match d["jumpState"].as_i64() {
        Some(4) => return spot.system.map(|s| Place { how: How::System, name: None, body: None, system: Some(s) }),
        _ if inside => How::In,
        _ => How::Near,
    }))
}
/// How often each place comes up in these runs, the most first. `None` is a run
/// whose place is not known, and is counted apart.
pub fn tally<'a>(places: impl Iterator<Item = Option<&'a Place>>) -> Value {
    let (mut all, mut unknown) = (BTreeMap::new(), 0);
    for p in places {
        let Some(p) = p else {
            unknown += 1;
            continue;
        };
        // On the way from a place is not a pickup there.
        let at = if p.how == How::Route { None } else { p.name.as_deref() };
        *all.entry((at, p.body.as_deref().filter(|_| at.is_some()), p.system.as_deref())).or_insert(0) += 1;
    }
    let mut rows: Vec<_> = all.into_iter().collect();
    // A named place before a bare system with the same count.
    rows.sort_by_key(|((name, ..), n)| (std::cmp::Reverse(*n), name.is_none()));
    let rows: Vec<Value> = rows.into_iter().map(|((name, body, system), n)| json!({"name":name,"body":body,"system":system,"n":n})).collect();
    json!({"places":rows,"unknown":unknown})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spot(name: &str, system: Option<&str>) -> Spot {
        Spot { name: name.into(), body: None, system: system.map(str::to_owned) }
    }
    fn inv(min: i64, raw: &str) -> Ev {
        Ev::Spot { at: min * MINUTE, spot: Spot::filed(raw).unwrap(), inside: true }
    }
    fn route(min: i64, name: &str) -> Ev {
        Ev::Spot { at: min * MINUTE, spot: Spot::shown(name).unwrap(), inside: false }
    }
    fn took(min: i64) -> Ev {
        Ev::Took { at: min * MINUTE, id: "a".into(), title: "Haul".into(), tags: vec![] }
    }
    fn at(events: Vec<Ev>) -> Option<(How, Option<String>, Option<String>)> {
        places(&events).remove("a").map(|p| (p.how, p.name, p.system))
    }
    fn is(how: How, name: &str, system: &str) -> Option<(How, Option<String>, Option<String>)> {
        let some = |s: &str| (!s.is_empty()).then(|| s.to_owned());
        Some((how, some(name), some(system)))
    }
    #[test]
    fn names() {
        assert_eq!(Spot::filed("Nyx_Levski"), Spot::shown("Levski"));
        assert_eq!(Spot::filed("RR_ARC_LEO"), Spot::shown("Baijini Point"));
        assert_eq!(Spot::filed("RR_ARC_L1"), Spot::shown("ARC-L1 Wide Forest Station"));
        assert_eq!(Spot::shown("ARC L1"), Some(spot("ARC-L1", Some("Stanton"))));
        assert_eq!(Spot::shown("PYR3 L2"), Some(spot("PYR3-L2", Some("Pyro"))));
        assert_eq!(Spot::filed("GrimHEX"), Spot::shown("Grim HEX"));
        assert_eq!(Spot::filed("RR_JP_NyxCastra"), Some(spot("Stanton Gateway", Some("Nyx"))));
        assert_eq!(Spot::filed("RR_JP_PyroStanton"), Some(spot("Stanton Gateway", Some("Pyro"))));
        assert_eq!(Spot::filed("RR_JP_StantonMagnus"), Some(spot("Nyx Gateway", Some("Stanton"))));
        // The name alone does not say which of the two it is.
        assert_eq!(Spot::shown("Stanton Gateway"), Some(spot("Stanton Gateway", None)));
        assert_eq!(Spot::shown("Nyx System"), Some(spot("", Some("Nyx"))));
        assert_eq!(Spot::filed("location_ht_a_habitation_xl_hub_001 (Devera's Square)"), Some(spot("Devera's Square", None)));
        let moon = Spot::filed("Outpost_PAF_Stanton2b_Attritus_1").unwrap();
        assert_eq!((moon.name.as_str(), moon.body.as_deref(), moon.system.as_deref()), ("Attritus 1", Some("Daymar"), Some("Stanton")));
        assert_eq!(Spot::filed("RR_P3_L1").unwrap().system.as_deref(), Some("Pyro"));
        assert_eq!(Spot::filed("TheCollectorAsteroid_Stanton4").unwrap().system.as_deref(), Some("Stanton"));
        assert_eq!((Spot::filed("INVALID_LOCATION_ID"), Spot::shown("Error")), (None, None));
    }
    #[test]
    fn from_both_sides() {
        let levski = "Nyx_Levski";
        assert_eq!(at(vec![inv(0, levski), took(30), inv(60, levski)]), is(How::In, "Levski", "Nyx"));
        assert_eq!(at(vec![inv(0, levski), took(1)]), is(How::In, "Levski", "Nyx"));
        assert_eq!(at(vec![inv(0, levski), took(9), route(10, "Nyx")]), is(How::Near, "Levski", "Nyx"));
        assert_eq!(at(vec![took(9), inv(12, levski)]), is(How::Near, "Levski", "Nyx"));
        assert_eq!(at(vec![route(5, "Levski"), took(6)]), is(How::Route, "Levski", "Nyx"));
        assert_eq!(at(vec![route(5, "Nyx"), took(6)]), is(How::Space, "", "Nyx"));
        // Orison and the station above it, with no jump in the log between.
        let (city, port) = ("Stanton2_Orison", "RR_CRU_LEO");
        assert_eq!(at(vec![inv(0, city), took(10), inv(20, port)]), is(How::System, "", "Stanton"));
        assert_eq!(at(vec![inv(0, city), took(19), inv(20, port)]), is(How::Near, "Seraphim Station", "Stanton"));
        // A name an hour away says nothing about the place.
        assert_eq!(at(vec![inv(0, levski), took(60)]), is(How::System, "", "Nyx"));
    }
    #[test]
    fn jumps_logins_and_deaths() {
        let levski = "Nyx_Levski";
        let jump = |min| Ev::Moved { at: min * MINUTE };
        assert_eq!(at(vec![inv(0, levski), jump(1), took(2)]), is(How::System, "", "Nyx"));
        assert_eq!(at(vec![took(2), Ev::Set { at: 3 * MINUTE }, inv(4, levski)]), is(How::System, "", "Nyx"));
        // Another login or another body can be in another system.
        assert_eq!(at(vec![inv(0, levski), Ev::On { at: MINUTE }, took(2)]), None);
        assert_eq!(at(vec![inv(0, levski), Ev::Dead { at: MINUTE }, took(2)]), None);
        let login = |system: &str| [Ev::On { at: MINUTE }, Ev::Law { at: MINUTE, system: system.into() }];
        let with = |a: [Ev; 2], b: Vec<Ev>| at(a.into_iter().chain(b).collect());
        assert_eq!(with(login("Pyro"), vec![took(2)]), is(How::System, "", "Pyro"));
        // Two systems around it, and no telling when the player crossed.
        assert_eq!(with(login("Pyro"), vec![took(2), jump(3), inv(4, levski)]), None);
        // A gateway is told apart by the system the player was in.
        assert_eq!(with(login("Nyx"), vec![route(2, "Stanton Gateway"), took(3)]), is(How::Route, "Stanton Gateway", "Nyx"));
        assert_eq!(with(login("Stanton"), vec![route(2, "Stanton Gateway"), took(3)]), is(How::Route, "Stanton Gateway", ""));
        // Announced again at a login, which is no pickup.
        assert_eq!(at(vec![inv(0, levski), took(1), Ev::On { at: 5 * MINUTE }, took(6), inv(7, "RR_ARC_LEO")]), is(How::In, "Levski", "Nyx"));
    }
    #[test]
    fn from_the_telemetry() {
        let told = Told::at(None);
        let frame = |d: Value| json!({"status":"On foot","data":d});
        let now = 100 * MINUTE;
        let events = [Ev::Took { at: now - 3000, id: "b".into(), title: "Haul".into(), tags: vec![] }];
        told.note(&events, &Value::Null, now);
        told.note(&events, &frame(json!({"location":""})), now);
        assert!(told.all().is_empty());
        told.note(&events, &frame(json!({"location":"Nyx System / Delamar / Levski","movement":"On foot"})), now);
        told.note(&events, &frame(json!({"location":"Stanton System"})), now + 3000);
        let place = |how, name: Option<&str>, body: Option<&str>, system: &str| Place {
            how,
            name: name.map(str::to_owned),
            body: body.map(str::to_owned),
            system: Some(system.into()),
        };
        assert_eq!(told.all()["b"], (now - 3000, place(How::In, Some("Levski"), None, "Nyx")));
        // An older one is not where the player is now.
        told.note(&[took(1)], &frame(json!({"location":"Nyx System"})), now);
        assert_eq!(told.all().len(), 1);
        let here = |d: Value| here(&d).unwrap();
        assert_eq!(here(json!({"location":"Stanton System / Crusader / Yela / GrimHEX","movement":"Seated"})), place(How::Near, Some("GrimHEX"), Some("Yela"), "Stanton"));
        assert_eq!(here(json!({"location":"Stanton System / Hurston","landed":true})), place(How::Near, Some("Hurston"), None, "Stanton"));
        assert_eq!(here(json!({"location":"Pyro System","movement":"Seated"})), place(How::Space, None, None, "Pyro"));
        assert_eq!(here(json!({"location":"Nyx System / Levski","jumpState":4})), place(How::System, None, None, "Nyx"));
    }
    #[test]
    fn counted_by_place() {
        let levski = |how| Place { how, name: Some("Levski".into()), body: None, system: Some("Nyx".into()) };
        let all = [Some(levski(How::In)), None, Some(levski(How::Near)), Some(levski(How::Route))];
        assert_eq!(
            tally(all.iter().map(Option::as_ref)),
            json!({"places":[{"name":"Levski","body":null,"system":"Nyx","n":2},{"name":null,"body":null,"system":"Nyx","n":1}],"unknown":1})
        );
    }
}
