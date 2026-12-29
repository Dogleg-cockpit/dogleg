//! Contracts that ask for goods the player may own already: the easy ones, and
//! the trades with Wikelo. What each asks for comes from the game's files, what
//! is owned from the storage scan and the log. The page does the sums, in
//! `public/handins.js`. Nothing here reaches the game.
use crate::{App, blueprints, control::Access, crafting, earnings, fixed::Fixed, ranks};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, LazyLock},
};

static TABLE: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(crate::tables::HANDINS).expect("valid hand-in table"));

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    /// The Wikelo trades the player works towards, by contract id.
    goals: BTreeSet<String>,
    /// The ranks the player set, by company.
    ranks: BTreeMap<String, ranks::Set>,
}
pub struct Handins {
    path: Option<String>,
    book: Mutex<Book>,
    /// How much history there was, the ranks set by hand, and the sum of both.
    #[allow(clippy::type_complexity)]
    tally: Mutex<Option<(usize, BTreeMap<String, ranks::Set>, BTreeMap<String, Value>)>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    goal: String,
    on: bool,
}
/// The lists of blueprints that these contracts hand out from.
static PRINTS: LazyLock<BTreeSet<i64>> =
    LazyLock::new(|| contracts().iter().filter_map(|c| c["prints"].as_i64()).collect());
pub fn contracts() -> &'static [Value] {
    TABLE["contracts"].as_array().map_or(&[], Vec::as_slice)
}
/// A contract is known by the first of its ids.
fn trade(id: &str) -> bool {
    contracts().iter().any(|c| c["wikelo"] == true && c["ids"][0] == id)
}
/// What a trade gives, by any of its ids.
pub fn gives(id: &str) -> Vec<(String, i64)> {
    let one = contracts().iter().find(|c| c["ids"].as_array().is_some_and(|ids| ids.iter().any(|i| i == id)));
    let all = one.and_then(|c| c["gives"].as_array()).into_iter().flatten();
    all.filter_map(|g| Some((g["name"].as_str()?.to_owned(), g["n"].as_i64()?))).collect()
}
/// What a mission takes, by its title: one kind of thing, in pieces. None when
/// several missions go by that title or it takes more than that.
pub fn takes(title: &str) -> Option<(&'static str, i64)> {
    let mut all = contracts().iter().filter(|c| c["title"] == title);
    let (one, None) = (all.next()?, all.next()) else { return None };
    let [want] = one["wants"].as_array()?.as_slice() else { return None };
    want["unit"].is_null().then_some(())?;
    Some((want["name"].as_str()?, want["n"].as_i64()?))
}
impl Handins {
    pub fn open(mock: bool) -> Self {
        Self::at((!mock).then(|| ".local/handins-live.json".to_owned()))
    }
    fn at(path: Option<String>) -> Self {
        let book = path.as_ref().map(crate::store::get).unwrap_or_default();
        Self { path, book: Mutex::new(book), tally: Mutex::new(None) }
    }
    fn edit(&self, edit: Edit) -> Result<(), StatusCode> {
        self.save(|book| {
            if !edit.on {
                book.goals.remove(&edit.goal);
            } else if trade(&edit.goal) {
                book.goals.insert(edit.goal);
            } else {
                return Err(StatusCode::NOT_FOUND);
            }
            Ok(())
        })
    }
    /// The player's own word on a rank, or none to go by the log again.
    pub fn rank(&self, who: String, least: Option<i64>) -> Result<(), StatusCode> {
        self.save(|book| {
            let Some(least) = least else {
                book.ranks.remove(&who);
                return Ok(());
            };
            if !ranks::step(&who, least) {
                return Err(StatusCode::NOT_FOUND);
            }
            book.ranks.insert(who, ranks::Set { least, at: earnings::now() });
            Ok(())
        })
    }
    fn save(&self, change: impl FnOnce(&mut Book) -> Result<(), StatusCode>) -> Result<(), StatusCode> {
        let mut book = self.book.lock().unwrap();
        let mut next = book.clone();
        change(&mut next)?;
        if let Some(path) = &self.path {
            let text = serde_json::to_vec(&next).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            crate::store::put(path, text).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        *book = next;
        Ok(())
    }
}
/// The terminal gives cryopods and the like as boxes with no amount.
pub fn cases(boxes: BTreeMap<(String, String), (u32, i64)>, places: &Value) -> Vec<Value> {
    boxes
        .into_iter()
        .map(|((place, name), (n, at))| {
            json!({"name":name,"n":n,"scu":false,"place":places[&place].as_str().unwrap_or("Unnamed place"),
                "at":at,"box":null,"doubt":false})
        })
        .collect()
}
/// One list of everything owned: `n` pieces, or SCU where `scu` is set. Things
/// in a Stor-All are at its station. Things left in a ship name the ship.
pub fn stock(lots: &[Value], items: &[Value], cases: &[Value], ships: &Value) -> Vec<Value> {
    let some = |v: &Value| v.as_f64().is_some_and(|n| n > 0.);
    let mut all: Vec<Value> = lots
        .iter()
        .filter(|l| some(&l["amount"]))
        .map(|l| {
            json!({"name":l["name"],"n":l["amount"],"scu":l["loose"] != true,"place":l["place"],
                "at":l["at"],"box":l["box"],"doubt":l["doubt"] == true})
        })
        .collect();
    for i in items {
        let boxed = i["station"].is_string();
        all.push(json!({"name":i["name"],"n":i["n"],"scu":false,"place":if boxed { &i["station"] } else { &i["place"] },
            "at":i["at"],"box":if boxed { i["place"].clone() } else { Value::Null },"doubt":i["doubt"] == true}));
    }
    all.extend(cases.iter().cloned());
    for s in ships.as_array().into_iter().flatten() {
        for i in s["items"].as_array().into_iter().flatten().filter(|i| some(&i["n"])) {
            all.push(json!({"name":i["name"],"n":i["n"],"scu":false,"place":s["near"],"ship":s["name"],
                "at":i["at"],"box":null,"doubt":false}));
        }
    }
    all
}
fn sample() -> Vec<Value> {
    let one = |name: &str, n: f64, scu: bool, place: &str| {
        json!({"name":name,"n":n,"scu":scu,"place":place,"at":1_790_000_000_000_i64,"box":null,"doubt":false})
    };
    vec![
        one("Construction Pieces", 40., true, "Levski"),
        one("Recycled Material Composite", 12., true, "Levski"),
        one("Construction Materials", 4., true, "Orison"),
        one("Desert Quasi Grazer Egg", 9., false, "Levski"),
        one("Wikelo Favor", 7., false, "Levski"),
        one("Cryopod (Living Vanduul)", 3., false, "Levski"),
        json!({"name":"Cryopod (Living Vanduul)","n":2,"scu":false,"place":"Orison","ship":"Drake Clipper",
            "at":1_790_000_000_000_i64,"box":null,"doubt":false}),
    ]
}
/// What each of those lists holds, and which of it the player has.
pub fn prints(library: &blueprints::Library) -> BTreeMap<String, Value> {
    PRINTS.iter().map(|n| (n.to_string(), library.list(*n))).collect()
}
/// What Wikelo wants that can be crafted, and whether the player can.
static CRAFTS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let wants = |c: &'static Value| c["wants"].as_array().into_iter().flatten().filter_map(|w| w["name"].as_str());
    let all: BTreeSet<_> = contracts().iter().filter(|c| c["wikelo"] == true).flat_map(wants).collect();
    let known: BTreeSet<_> = blueprints::items().iter().filter_map(|i| i["name"].as_str()).collect();
    all.intersection(&known).copied().collect()
});
pub fn crafts(library: &blueprints::Library) -> BTreeMap<&'static str, bool> {
    let have = library.owned();
    let mine: BTreeSet<_> = blueprints::items()
        .iter()
        .filter(|i| i["id"].as_str().is_some_and(|id| have.contains_key(id)))
        .filter_map(|i| i["name"].as_str())
        .collect();
    CRAFTS.iter().map(|name| (*name, mine.contains(name))).collect()
}
/// The reputation on every scale. Many pages ask at once, and the history is
/// long, so it is added up again only when it grew.
pub fn ranks(app: &App) -> BTreeMap<String, Value> {
    let set = app.handins.book.lock().unwrap().ranks.clone();
    if app.feed.simulated {
        let own = set.iter().map(|(who, s)| (who.clone(), json!({"points":s.least,"set":s.at})));
        let some = ["Adagio Holdings", "InterSec Defense Solutions"].map(|who| (who.into(), json!({"points":900,"set":null})));
        return some.into_iter().chain(own).collect();
    }
    let size = app.runs.size();
    let mut tally = app.handins.tally.lock().unwrap();
    if tally.as_ref().is_none_or(|t| t.0 != size || t.1 != set) {
        let all = ranks::all(&app.runs.events().0, &set);
        *tally = Some((size, set, all));
    }
    tally.as_ref().map(|t| t.2.clone()).unwrap_or_default()
}
/// The missions that have to be done once before others are offered: whether
/// the log has it done, or has one taken that comes after it.
pub fn opened(events: &[crate::runs::Ev]) -> BTreeSet<&'static str> {
    use crate::runs::{Ev, How};
    let mut kinds: BTreeMap<&str, &str> = BTreeMap::new();
    let (mut taken, mut done) = (BTreeSet::new(), BTreeSet::new());
    for e in events {
        match e {
            Ev::Kind { id, kind, .. } => drop(kinds.insert(id, kind)),
            Ev::Took { id, .. } => drop(taken.insert(id.as_str())),
            Ev::Closed { id, how: How::Done, .. } => drop(done.insert(id.as_str())),
            _ => {}
        }
    }
    let of = |ids: &BTreeSet<&str>| -> BTreeSet<&str> { ids.iter().filter_map(|id| kinds.get(id).copied()).collect() };
    let (taken, done) = (of(&taken), of(&done));
    let any = |ids: &Value, all: &BTreeSet<&str>| ids.as_array().into_iter().flatten().filter_map(Value::as_str).any(|id| all.contains(id));
    let firsts = TABLE["firsts"].as_object().into_iter().flatten();
    firsts.filter(|(_, f)| any(&f["by"], &done) || any(&f["for"], &taken)).map(|(tag, _)| tag.as_str()).collect()
}
fn view(app: &App, control: bool) -> Value {
    let stock = if app.feed.simulated {
        sample()
    } else {
        let (lots, items) = crafting::stock(app);
        let cases = cases(app.inventory.ashore(app.scan.cases()), &app.inventory.stations());
        stock(&lots, &items, &cases, &app.inventory.view(&app.scan.found())["ships"])
    };
    let ranks = ranks(app);
    let points = ranks::plain(&ranks);
    // The missions that pay in what Wikelo takes, by contract.
    let jobs = TABLE["sources"]["trips"].as_array().into_iter().flatten().filter_map(|t| t["jobs"].as_array()).flatten();
    let closed: BTreeMap<_, _> =
        jobs.filter_map(|j| j["id"].as_str()).filter_map(|id| Some((id, ranks::verdict([id], &points, true)?))).collect();
    let events = if app.feed.simulated { vec![] } else { app.runs.events().0 };
    json!({"ranks":ranks,"closed":closed,"opened":opened(&events),"stock":stock,"prints":prints(&app.blueprints),"crafts":crafts(&app.blueprints),"goals":app.handins.book.lock().unwrap().goals,"control":control,
        // Pay follows the rule of the earnings report.
        "paid":if control { app.feed.earnings.paid() } else { BTreeMap::new() }})
}
pub async fn table(asked: HeaderMap) -> Response {
    static SENT: LazyLock<Fixed> = LazyLock::new(|| Fixed::of(&TABLE));
    SENT.answer(&asked)
}
#[derive(Deserialize)]
pub struct Ask {
    /// The mark of the last answer. The same one again sends nothing.
    seen: Option<String>,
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
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(ask): Query<Ask>,
) -> Response {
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
    app.handins.edit(edit)?;
    Ok(answer(&app, true, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every way to fill a need, as plain needs.
    fn plain(need: &Value) -> Vec<&Value> {
        match need["ways"].as_array() {
            Some(ways) => ways.iter().flat_map(|w| w.as_array().unwrap()).collect(),
            None => vec![need],
        }
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn every_contract_can_be_shown() {
        assert_eq!(&TABLE["version"], blueprints::version());
        let mut ids = BTreeSet::new();
        for c in contracts() {
            assert!(c["title"].as_str().is_some_and(|t| !t.is_empty() && !t.contains('[')), "{c}");
            assert!(ids.insert(c["ids"][0].as_str().unwrap()), "{c}");
            // Whoever asks for a rank has a list of them.
            let limits = std::iter::once((&c["org"], c)).chain(c["guild"].as_array().into_iter().flatten().map(|g| (&g["who"], g)));
            for (who, l) in limits.filter(|(_, l)| l["below"].is_i64() || (l["least"].is_i64() && c["wikelo"] != true)) {
                let known = |n: &Value| n.is_null() || ranks::step(who.as_str().unwrap(), n.as_i64().unwrap());
                assert!(known(&l["least"]) && known(&l["below"]), "{c}");
            }
            // Only a trade with Wikelo pays nothing.
            assert_eq!(c["wikelo"] == true, c["pay"][1].as_i64().is_none(), "{c}");
            assert!(c["paid"].is_boolean() && c["where"]["spots"].is_array(), "{c}");
            assert!(c["from"]["systems"].is_array(), "{c}");
            assert!(c["first"].is_null() || TABLE["firsts"][c["first"].as_str().unwrap()]["title"].is_string(), "{c}");
            let wants = c["wants"].as_array().unwrap();
            assert!(!wants.is_empty(), "{c}");
            for n in wants.iter().flat_map(plain) {
                assert!(n["name"].is_string() && n["n"].as_f64().is_some_and(|n| n > 0.), "{c}");
            }
        }
        // Every list has something in it.
        let library = blueprints::Library::open(true);
        assert!(PRINTS.len() > 20);
        for n in PRINTS.iter() {
            let list = library.list(*n);
            assert!(!list["items"].as_array().unwrap().is_empty() || list["more"] != 0, "{n}");
        }
        // Every source belongs to a trip or says where it is, and who says so.
        let sources = &TABLE["sources"];
        let trips: Vec<_> = sources["trips"].as_array().unwrap().iter().map(|t| &t["id"]).collect();
        for (name, list) in sources["items"].as_object().unwrap() {
            for s in list.as_array().unwrap() {
                assert!(trips.contains(&&s["trip"]) || (s["where"].is_string() && s["from"].is_string()), "{name}");
            }
        }
        assert!(CRAFTS.len() > 30 && CRAFTS.contains(&"Parallax Energy Assault Rifle"));
        // The files name no goods for two of Wikelo's trades.
        let trades: Vec<_> = contracts().iter().filter(|c| c["wikelo"] == true).collect();
        let bare = trades.iter().filter(|c| !c["gives"].is_array());
        assert!(trades.len() > 50 && bare.count() <= 2);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn what_a_title_takes() {
        assert_eq!(takes("Living Vanduul Sample"), Some(("Cryopod (Living Vanduul)", 5)));
        // Two kinds of goods, and a title of several missions.
        assert_eq!(takes("Recover Vanduul Tech"), None);
        assert_eq!(takes("Alliance Aid: Large Supply of Research Resource"), None);
        assert_eq!(takes("Retake Boarded Vessel"), None);
    }
    #[test]
    fn owned_things_are_one_list() {
        let lots = [
            json!({"name":"Iron","amount":2.5,"loose":false,"place":"Levski","at":5,"box":null,"doubt":false}),
            json!({"name":"Dolivine","amount":8.0,"loose":true,"place":"Levski","at":5,"box":"Red","doubt":true}),
            json!({"name":"Gold","amount":0.0,"loose":false,"place":"Levski","at":5,"box":null,"doubt":false}),
        ];
        let items = [
            json!({"name":"Atlas","n":2,"place":"Orison","at":6}),
            json!({"name":"Beacon","n":1,"place":"Blue","station":"Levski","at":6,"doubt":true}),
        ];
        let ships = json!([{"name":"Clipper","near":"Orison","items":[{"name":"Atlas","n":1,"at":7}]}]);
        let all = stock(&lots, &items, &[json!({"name":"Pod"})], &ships);
        let names: Vec<_> = all.iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Iron", "Dolivine", "Atlas", "Beacon", "Pod", "Atlas"]);
        assert_eq!((&all[0]["scu"], &all[1]["scu"]), (&json!(true), &json!(false)));
        assert_eq!((&all[3]["place"], &all[3]["box"], &all[3]["doubt"]), (&json!("Levski"), &json!("Blue"), &json!(true)));
        assert_eq!((&all[5]["place"], &all[5]["ship"]), (&json!("Orison"), &json!("Clipper")));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn only_a_trade_can_be_a_goal() {
        let book = Handins::at(None);
        let id = |wikelo: bool| {
            let one = contracts().iter().find(|c| (c["wikelo"] == true) == wikelo).unwrap();
            one["ids"][0].as_str().unwrap().to_owned()
        };
        book.edit(Edit { goal: id(true), on: true }).unwrap();
        assert_eq!(book.edit(Edit { goal: id(false), on: true }), Err(StatusCode::NOT_FOUND));
        assert_eq!(book.book.lock().unwrap().goals.len(), 1);
        book.edit(Edit { goal: id(true), on: false }).unwrap();
        assert!(book.book.lock().unwrap().goals.is_empty());
        let rank = |least| book.rank("Adagio Holdings".into(), least);
        rank(Some(750)).unwrap();
        assert_eq!(book.book.lock().unwrap().ranks["Adagio Holdings"].least, 750);
        assert_eq!(rank(Some(751)), Err(StatusCode::NOT_FOUND));
        rank(None).unwrap();
        assert!(book.book.lock().unwrap().ranks.is_empty());
    }
}
