//! The player's reputation with each company, as far as the game's log tells.
//! It never names a rank. It names every contract that was taken and how it
//! ended, and the game's files say what each asks for and gives. The sum can be
//! too low, since work from before the first log is missing, so the player can
//! set a rank by hand, and later contracts count on from there. Every page that
//! lists missions asks here whether one is offered at those ranks.
use crate::{
    App, blueprints,
    control::Access,
    handins,
    runs::{Ev, How},
};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::{Arc, LazyLock},
};

#[derive(Deserialize)]
struct Kind {
    /// Contracts of one name share this number.
    like: u32,
    /// It was taken out of the game, so it only counts for the past.
    #[serde(default)]
    gone: bool,
    /// The scale, the least points it is offered at, and the points from which
    /// it is not any more. Zero for none.
    needs: Vec<(String, i64, i64)>,
    /// On which scale it counts, by how much, and whether that is when it is
    /// done (0), failed (1) or left (2).
    gives: Vec<(String, i64, u8)>,
}
#[derive(Deserialize)]
struct Table {
    ladders: BTreeMap<String, Vec<(String, i64)>>,
    kinds: HashMap<String, Kind>,
}
static TABLE: LazyLock<Table> = LazyLock::new(|| serde_json::from_str(crate::tables::RANKS).expect("valid rank table"));
static ALIKE: LazyLock<HashMap<u32, Vec<&'static Kind>>> = LazyLock::new(|| {
    let mut all: HashMap<u32, Vec<_>> = HashMap::new();
    TABLE.kinds.values().for_each(|k| all.entry(k.like).or_default().push(k));
    all
});
/// Which pages list missions that go by each scale.
static PAGES: LazyLock<BTreeMap<&'static str, BTreeSet<&'static str>>> = LazyLock::new(|| {
    let mut all: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    let goods: HashSet<&str> = handins::contracts().iter().filter_map(|c| c["ids"].as_array()).flatten().filter_map(Value::as_str).collect();
    for (id, kind) in &TABLE.kinds {
        for (who, ..) in &kind.needs {
            let pages = all.entry(who.as_str()).or_default();
            if goods.contains(id.as_str()) {
                pages.insert("Hand-ins");
            }
            if blueprints::pays(id) {
                pages.insert("Blueprints");
            }
        }
    }
    all
});

/// A rank the player set: the reputation it begins at, and when.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub least: i64,
    pub at: i64,
}
pub type Points = BTreeMap<String, i64>;
/// Whether a company has a rank that begins there.
pub fn step(who: &str, least: i64) -> bool {
    TABLE.ladders.get(who).is_some_and(|all| all.iter().any(|r| r.1 == least))
}
/// What keeps one contract from being offered: whether the rank is too high for
/// it, and which one it takes.
fn blocked(kind: &Kind, points: &Points) -> Option<(bool, String)> {
    kind.needs.iter().find_map(|(who, least, below)| {
        let mine = points.get(who).copied().unwrap_or(0);
        let past = *below != 0 && mine >= *below;
        if !past && mine >= *least {
            return None;
        }
        let ladder = TABLE.ladders.get(who)?;
        let name = |to: i64| ladder.iter().rev().find(|r| r.1 <= to).map_or("", |r| r.0.as_str());
        Some((past, if past { format!("{} or lower with {who}", name(below - 1)) } else { format!("{} with {who}", name(*least)) }))
    })
}
/// The same for a mission that several contracts stand for: nothing when one of
/// them is offered, or when the files say nothing about it. `alike` takes in
/// all contracts of the same name.
pub fn verdict<'a>(ids: impl IntoIterator<Item = &'a str>, points: &Points, alike: bool) -> Option<Value> {
    let own: Vec<&Kind> = ids.into_iter().filter_map(|id| TABLE.kinds.get(id)).filter(|k| !k.gone).collect();
    let all: Vec<&Kind> = if alike { own.iter().flat_map(|k| &ALIKE[&k.like]).copied().collect() } else { own };
    let mut why: Option<(bool, String)> = None;
    for kind in all {
        let (past, text) = blocked(kind, points)?;
        // A rank to work towards says more than one that is behind.
        if why.as_ref().is_none_or(|w| w.0 && !past) {
            why = Some((past, text));
        }
    }
    why.map(|(past, needs)| json!({"past":past,"needs":needs}))
}
/// The points on every scale, and when the player set them.
pub fn plain(all: &BTreeMap<String, Value>) -> Points {
    all.iter().filter_map(|(who, v)| Some((who.clone(), v["points"].as_i64()?))).collect()
}
/// The reputation with every company, by its name. `events` are in order.
pub fn all(events: &[Ev], set: &BTreeMap<String, Set>) -> BTreeMap<String, Value> {
    let mut points: BTreeMap<&str, i64> = set.iter().map(|(who, s)| (who.as_str(), s.least)).collect();
    // What came before the player set a rank is in it already.
    let counts = |who: &str, at: i64| set.get(who).is_none_or(|s| at > s.at);
    // The log can name the kind after it says that the contract was taken.
    let kinds: HashMap<&str, &Kind> = events
        .iter()
        .filter_map(|e| match e {
            Ev::Kind { id, kind, .. } => Some((id.as_str(), TABLE.kinds.get(kind)?)),
            _ => None,
        })
        .collect();
    let (mut taken, mut closed) = (HashSet::new(), HashSet::new());
    for e in events {
        match e {
            // A login announces a held contract again.
            Ev::Took { at, id, .. } if taken.insert(id) => {
                let needs = kinds.get(id.as_str()).map_or(&[][..], |k| &k.needs);
                for (who, least, _) in needs.iter().filter(|n| n.1 > 0 && counts(&n.0, *at)) {
                    let p = points.entry(who).or_default();
                    *p = (*p).max(*least);
                }
            }
            // One that only says it is over comes with another that says how.
            Ev::Closed { at, id, how } if *how != How::Ended && closed.insert(id) => {
                let end = match how {
                    How::Done => 0,
                    How::Failed => 1,
                    _ => 2,
                };
                let Some(kind) = kinds.get(id.as_str()) else { continue };
                for (who, n, _) in kind.gives.iter().filter(|g| g.2 == end && counts(&g.0, *at)) {
                    let p = points.entry(who).or_default();
                    *p = (*p + n).max(0);
                }
            }
            _ => {}
        }
    }
    points.into_iter().map(|(who, n)| (who.to_owned(), json!({"points":n,"set":set.get(who).map(|s| s.at)}))).collect()
}

/// Every scale with the player's place on it and the missions that go by it.
fn board(all: &BTreeMap<String, Value>) -> Vec<Value> {
    let points = plain(all);
    // Contracts of one name are one mission.
    let mut missions: BTreeMap<&str, BTreeMap<u32, bool>> = BTreeMap::new();
    for kind in TABLE.kinds.values().filter(|k| !k.gone) {
        for (who, ..) in &kind.needs {
            *missions.entry(who).or_default().entry(kind.like).or_default() |= blocked(kind, &points).is_none();
        }
    }
    TABLE
        .ladders
        .iter()
        .map(|(who, steps)| {
            let (mine, own) = (missions.get(who.as_str()), &all.get(who));
            json!({"who":who,"steps":steps,"known":own.is_some(),
                "points":own.map_or(json!(0), |v| v["points"].clone()),"set":own.map(|v| v["set"].clone()),
                "all":mine.map_or(0, BTreeMap::len),"open":mine.map_or(0, |m| m.values().filter(|on| **on).count()),
                "pages":PAGES.get(who.as_str())})
        })
        .collect()
}
fn view(app: &App, control: bool) -> Value {
    json!({"ladders":board(&handins::ranks(app)),"control":control})
}
#[derive(Deserialize)]
pub struct Ask {
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
}
/// The rank with a company, by the reputation it begins at. Without one it goes
/// back to what the log adds up to.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    who: String,
    least: Option<i64>,
}
fn answer(app: &App, control: bool, seen: Option<&str>) -> Response {
    let mut view = view(app, control);
    let mark = crate::fixed::mark(&view);
    if seen == Some(&mark) {
        return StatusCode::NO_CONTENT.into_response();
    }
    view["mark"] = mark.into();
    Json(view).into_response()
}
pub async fn get(State(app): State<Arc<App>>, Extension(access): Extension<Access>, Query(ask): Query<Ask>) -> Response {
    answer(&app, access.control, ask.seen.as_deref())
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Response, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    app.handins.rank(edit.who, edit.least)?;
    Ok(answer(&app, true, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    const LARGE: &str = "acf17ba4-4007-466c-9081-72aee28232b3";
    const WHO: &str = "Adagio Holdings";
    fn one(id: &str, at: i64, how: How) -> [Ev; 3] {
        let id = || id.to_owned();
        [
            Ev::Took { at, id: id(), title: "Demo".into(), tags: vec![] },
            Ev::Kind { at: at + 1, id: id(), kind: LARGE.into(), name: String::new() },
            Ev::Closed { at: at + 2, id: id(), how },
        ]
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn contracts_add_up_to_a_rank() {
        let mut events = one("a", 10, How::Done).to_vec();
        let points = |events: &[Ev], set: &BTreeMap<String, Set>| all(events, set).remove(WHO);
        // It asks for 750 and gives 150.
        assert_eq!(points(&events, &BTreeMap::new()).unwrap(), json!({"points":900,"set":null}));
        // Said twice, it counts once. One that was given up gives nothing.
        events.extend(one("a", 20, How::Done));
        events.extend(one("b", 30, How::Left));
        assert_eq!(points(&events, &BTreeMap::new()).unwrap()["points"], 900);
        events.extend(one("c", 40, How::Done));
        assert_eq!(points(&events, &BTreeMap::new()).unwrap()["points"], 1050);
        // A rank set by hand stands, also a lower one, and later work adds to it.
        let set = |least, at| BTreeMap::from([(WHO.to_owned(), Set { least, at })]);
        assert_eq!(points(&events, &set(350, 50)).unwrap(), json!({"points":350,"set":50}));
        assert_eq!(points(&events, &set(4800, 35)).unwrap()["points"], 4950);
        assert!(points(&[], &BTreeMap::new()).is_none());
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_mission_follows_the_ranks() {
        let at = |n| Points::from([(WHO.to_owned(), n)]);
        assert_eq!(verdict([LARGE], &at(750), false), None);
        assert_eq!(verdict([LARGE], &at(100), false), Some(json!({"past":false,"needs":"Contractor with Adagio Holdings"})));
        // One that is not in the files, and one that asks for nothing.
        assert_eq!(verdict(["none"], &at(0), true), None);
        let small = TABLE.kinds.iter().find(|(_, k)| k.needs == [(WHO.to_owned(), 0, 350)]).unwrap();
        assert_eq!(verdict([small.0.as_str()], &at(100), false), None);
        assert_eq!(verdict([small.0.as_str()], &at(400), false), Some(json!({"past":true,"needs":"Applicant or lower with Adagio Holdings"})));
        // Together they are one mission, which is offered when either is.
        assert_eq!(verdict([small.0.as_str(), LARGE], &at(750), false), None);
        for who in ["Recco Battaglia", "Red Wind Linehaul", "Red Wind Linehaul (Hauling)", "Vaughn", "Wikelo Emporium"] {
            assert!(TABLE.ladders.contains_key(who), "{who}");
        }
        // Covalex's hauls are an older kind of contract, kept elsewhere in the files.
        let haul = &TABLE.kinds["488c7ef4-f894-421e-ad74-9924ce8d5d3f"];
        assert_eq!((haul.needs[0].0.as_str(), haul.gives.len()), ("Covalex (Hauling)", 1));
        for (who, steps) in &TABLE.ladders {
            assert!(steps.is_sorted_by_key(|s| s.1) && steps.iter().all(|s| !s.0.is_empty()), "{who}");
        }
        for (who, least, below) in TABLE.kinds.values().flat_map(|k| &k.needs) {
            // A few ask for a rank that nobody can reach yet.
            let top = TABLE.ladders[who].last().unwrap().1;
            assert!((*least == 0 || *least > top || step(who, *least)) && (*below == 0 || step(who, *below)), "{who}");
        }
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn both_tables_are_of_one_version() {
        let own: Value = serde_json::from_str(crate::tables::RANKS).unwrap();
        assert_eq!(&own["version"], crate::blueprints::version());
        assert!(TABLE.kinds.len() > 500);
    }
    #[test]
    #[ignore = "Reads a copy of this PC's own contract history"]
    fn local_ranks() {
        let saved: Value = serde_json::from_slice(&std::fs::read(".local/runs-live.json").unwrap()).unwrap();
        let logs: BTreeMap<String, Vec<Ev>> = serde_json::from_value(saved["logs"].clone()).unwrap();
        let mut events: Vec<Ev> = logs.into_values().flatten().collect();
        events.sort_by_key(Ev::at);
        let all = all(&events, &BTreeMap::new());
        for l in board(&all) {
            println!("{} | {} | {} of {} | {}", l["who"], l["points"], l["open"], l["all"], l["pages"]);
        }
        // For a look at the page, in the folder with the copy.
        std::fs::write("ranks.json", json!({"mark":"copy","control":true,"ladders":board(&all)}).to_string()).unwrap();
    }
}
