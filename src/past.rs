//! What the game's old logs still say about earlier months: goods sold, pay
//! for contracts until 3 November, the average frame rate of each start of the
//! game and what sales terminals had for sale. `runs` reads the logs. Costs are
//! not in them, so nothing here is a profit.
use crate::{App, control::Access, earnings, runs::{Ev, How}};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

/// A terminal turns a sale down within this time. In the logs it took 5.5
/// seconds at most.
const ANSWER: i64 = 10_000;
/// Contracts that end together are paid together, this close to each other.
const TOGETHER: i64 = 2_000;
/// Shorter than this is a level that hardly ran.
const BRIEF: i64 = 120;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sale {
    pub at: i64,
    pub name: String,
    pub kind: &'static str,
    pub scu: i64,
    pub paid: i64,
    pub place: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pay {
    pub at: i64,
    pub paid: i64,
    /// The contract, when no other one can have been meant.
    pub title: Option<String>,
    /// The missions that each got this much.
    #[serde(skip)]
    pub ids: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Level {
    pub at: i64,
    pub fps: f64,
    pub secs: i64,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stock {
    pub name: String,
    pub place: String,
    /// The largest box, in SCU.
    pub largest: u32,
    pub at: i64,
}
/// Where the player last was, for terminals whose name is that of many.
#[derive(Default)]
struct Here(Option<String>);
impl Here {
    fn note(&mut self, e: &Ev) {
        match e {
            Ev::Spot { spot, .. } if !spot.name.is_empty() => {
                self.0 = Some(match &spot.system {
                    Some(system) => format!("{}, {system}", spot.name),
                    None => spot.name.clone(),
                });
            }
            Ev::Spot { .. } | Ev::Moved { .. } | Ev::Dead { .. } | Ev::On { .. } => self.0 = None,
            _ => {}
        }
    }
    fn shop(&self, raw: &str) -> String {
        let known = [
            ("Levski", "Levski, Nyx"),
            ("GrimHex", "GrimHEX, Stanton"),
            ("Lorville", "Lorville, Stanton"),
            ("NewBabbage", "New Babbage, Stanton"),
        ];
        let named = known.iter().find(|(part, _)| raw.contains(part)).map(|(_, name)| (*name).to_owned());
        named.or_else(|| self.0.clone()).unwrap_or_else(|| "Station not known".into())
    }
}
/// The sales that went through. The game logs the request, and a refusal after it.
pub fn sales(events: &[Ev]) -> Vec<Sale> {
    let (mut here, mut out) = (Here::default(), Vec::<Sale>::new());
    for e in events {
        here.note(e);
        match e {
            Ev::Sold { at, name, scu, paid, shop } => {
                let sale = Sale { at: *at, name: name.clone(), kind: earnings::goods(name), scu: *scu, paid: *paid, place: here.shop(shop) };
                // The log in use can be among the old ones already.
                if out.last() != Some(&sale) {
                    out.push(sale);
                }
            }
            Ev::Refused { at } if out.last().is_some_and(|s| at - s.at <= ANSWER) => {
                out.pop();
            }
            _ => {}
        }
    }
    out
}
/// What contracts paid, with the contract where there is no doubt. The log
/// names none, but they come as many at a time as contracts end.
pub fn pays(events: &[Ev]) -> Vec<Pay> {
    let mut titles: HashMap<&str, &str> = HashMap::new();
    for e in events {
        if let Ev::Took { id, title, .. } = e {
            titles.entry(id).or_insert(title);
        }
    }
    let (mut ended, mut seen) = (HashSet::new(), HashSet::new());
    let (mut out, mut paid, mut done, mut last) = (vec![], vec![], vec![], 0);
    let mut close = |paid: &mut Vec<(i64, i64)>, done: &mut Vec<&str>| {
        let names: Vec<Option<&&str>> = done.iter().map(|id| titles.get(id)).collect();
        let whole = paid.len() == done.len();
        let one = names.first().copied().flatten().filter(|t| whole && names.iter().all(|n| *n == Some(*t)));
        let same = whole && paid.iter().all(|p| p.1 == paid[0].1);
        for (i, (at, paid)) in paid.drain(..).enumerate() {
            let ids = if same { vec![done[i].to_owned()] } else { vec![] };
            out.push(Pay { at, paid, title: one.map(|t| (*t).to_owned()), ids });
        }
        done.clear();
    };
    for e in events {
        let near = match e {
            Ev::Paid { at, n, .. } => seen.insert((*at, *n)),
            Ev::Closed { id, how: How::Done, .. } => ended.insert(id.as_str()),
            _ => false,
        };
        if !near {
            continue;
        }
        if e.at() - last > TOGETHER {
            close(&mut paid, &mut done);
        }
        last = e.at();
        match e {
            Ev::Paid { at, paid: n, .. } => paid.push((*at, *n)),
            Ev::Closed { id, .. } => done.push(id),
            _ => {}
        }
    }
    close(&mut paid, &mut done);
    out
}
/// The average of each start of the game, menus and loading included.
pub fn levels(events: &[Ev]) -> Vec<Level> {
    let (mut out, mut open): (Vec<Level>, Option<Level>) = (vec![], None);
    let mut last = 0;
    let mut close = |l: Option<Level>| out.extend(l.filter(|l| l.secs >= BRIEF));
    for e in events {
        match e {
            // The same log can be there twice, as the one in use and as an old one.
            Ev::Build { at, name } if open.as_ref().is_none_or(|l| l.at != *at) => {
                close(open.replace(Level { at: *at, fps: 0., secs: 0, name: name.clone() }));
            }
            Ev::Level { at, fps, secs } if *at != last => {
                last = *at;
                if let Some(l) = &mut open {
                    let all = l.fps * l.secs as f64 + f64::from(*fps) * *secs as f64;
                    l.secs += secs;
                    l.fps = if l.secs > 0 { all / l.secs as f64 } else { 0. };
                }
            }
            _ => {}
        }
    }
    close(open);
    for l in &mut out {
        l.fps = (l.fps * 10.).round() / 10.;
    }
    out
}
/// The goods by the name the price list has, where it is only spelled otherwise.
fn good(raw: &str) -> String {
    let plain = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    if let Some(size) = raw.strip_prefix("ShipAmmoSize") {
        return format!("Ship Ammunition - Size {size}");
    }
    match raw {
        "RMC" => return "Recycled Material Composite".into(),
        "Flourine" => return "Fluorine".into(),
        "ShipCountermeasuresDecoy" => return "Ship Decoy Countermeasures".into(),
        "ShipCountermeasuresNoise" => return "Ship Noise Countermeasures".into(),
        _ => {}
    }
    if let Some(name) = earnings::commodities().find(|n| plain(n) == plain(raw)) {
        return name.clone();
    }
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii_uppercase() && out.ends_with(|p: char| p.is_ascii_lowercase()) {
            out.push(' ');
        }
        out.push(if c == '_' { ' ' } else { c });
    }
    out
}
/// What terminals had for sale the last time they were open. What they buy is
/// not in the log.
pub fn stock(events: &[Ev]) -> Vec<Stock> {
    let mut here = Here::default();
    let mut all: BTreeMap<(String, String), (u32, i64)> = BTreeMap::new();
    for e in events {
        here.note(e);
        if let Ev::Stock { at, shop, goods } = e {
            let place = here.shop(shop);
            for (raw, largest) in goods {
                all.insert((good(raw), place.clone()), (*largest, *at));
            }
        }
    }
    all.into_iter().map(|((name, place), (largest, at))| Stock { name, place, largest, at }).collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    seen: Option<String>,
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
        let (events, left) = app.runs.events();
        let mut view = json!({"left":left,"since":events.first().map(Ev::at),"sales":sales(&events),"pays":pays(&events)});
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
    use crate::pickup::Spot;
    fn sold(at: i64, paid: i64, shop: &str) -> Ev {
        Ev::Sold { at, name: "Gold".into(), scu: 2, paid, shop: shop.into() }
    }
    #[test]
    fn refused_sales_do_not_count() {
        let events = [
            sold(1_000, 50, "SCShop_Levski_CargoOffice_Commodities"),
            sold(1_000, 50, "SCShop_Levski_CargoOffice_Commodities"),
            sold(20_000, 70, "SCShop_Admin_lt_base_g"),
            Ev::Refused { at: 20_300 },
            Ev::Refused { at: 60_000 },
            Ev::Spot { at: 70_000, spot: Spot { name: "ARC-L1".into(), body: None, system: Some("Stanton".into()) }, inside: true },
            sold(80_000, 90, "SCShop_Admin_lt_base_g"),
            Ev::Moved { at: 90_000 },
            sold(95_000, 90, "SCShop_Admin_lt_base_g"),
        ];
        let list: Vec<_> = sales(&events).into_iter().map(|s| (s.at, s.paid, s.place)).collect();
        assert_eq!(list, [
            (1_000, 50, "Levski, Nyx".to_owned()),
            (80_000, 90, "ARC-L1, Stanton".to_owned()),
            (95_000, 90, "Station not known".to_owned()),
        ]);
    }
    #[test]
    fn pay_goes_to_a_contract_only_without_doubt() {
        let took = |id: &str, title: &str| Ev::Took { at: 0, id: id.into(), title: title.into(), tags: vec![] };
        let done = |at, id: &str| Ev::Closed { at, id: id.into(), how: How::Done };
        let paid = |at, paid, n| Ev::Paid { at, paid, n };
        let mut events: Vec<Ev> = ["a", "b", "c"].iter().map(|id| took(id, "Haul")).collect();
        events.extend([took("d", "Hunt"), took("e", "Hunt")]);
        events.extend([
            // One alone, said twice, and the same notice from a second log.
            done(10_000, "a"), done(10_100, "a"), paid(10_200, 5, 1), paid(10_200, 5, 1),
            // Two of one name with two sums: the name is sure, which is which is not.
            done(20_000, "b"), done(20_000, "c"), paid(20_100, 5, 2), paid(20_100, 8, 3),
            // Two names.
            done(30_000, "d"), done(30_000, "x"), paid(30_100, 9, 4), paid(30_100, 7, 5),
            // More paid than ended here, as when a crew mate shares one.
            done(40_000, "e"), paid(40_100, 9, 6), paid(40_100, 9, 7),
        ]);
        let list = pays(&events);
        let brief: Vec<_> = list.iter().map(|p| (p.paid, p.title.as_deref(), p.ids.len())).collect();
        assert_eq!(brief, [
            (5, Some("Haul"), 1), (5, Some("Haul"), 0), (8, Some("Haul"), 0),
            (9, None, 0), (7, None, 0), (9, None, 0), (9, None, 0),
        ]);
        assert_eq!(list[0].ids, ["a"]);
    }
    #[test]
    fn one_average_for_each_start() {
        let build = |at, name: &str| Ev::Build { at, name: name.into() };
        let events = [
            build(1, "4.9.1"),
            Ev::Level { at: 10, fps: 60., secs: 300 },
            Ev::Level { at: 10, fps: 60., secs: 300 },
            Ev::Level { at: 20, fps: 30., secs: 100 },
            build(30, "4.9.1"),
            Ev::Level { at: 40, fps: 20., secs: 60 },
        ];
        let list = levels(&events);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].fps, list[0].secs, list[0].at), (52.5, 400, 1));
    }
    #[test]
    fn a_terminal_keeps_its_last_list() {
        let goods = |list: &[(&str, u32)]| list.iter().map(|(n, b)| ((*n).to_owned(), *b)).collect();
        let shop = "SCShop_Levski_CargoOffice_Commodities".to_owned();
        let events = [
            Ev::Stock { at: 1, shop: shop.clone(), goods: goods(&[("RMC", 8), ("Pressurized_Ice", 32)]) },
            Ev::Stock { at: 2, shop, goods: goods(&[("RMC", 16), ("PlasmaFuel", 2)]) },
        ];
        let list: Vec<_> = stock(&events).into_iter().map(|s| (s.name, s.largest, s.at)).collect();
        assert_eq!(list, [
            ("Plasma Fuel".to_owned(), 2, 2),
            ("Pressurized Ice".to_owned(), 32, 1),
            ("Recycled Material Composite".to_owned(), 16, 2),
        ]);
    }
    /// The real logs of this PC, read as LIVE reads them.
    #[test]
    #[ignore = "Reads this PC's own logs"]
    fn local_past() {
        let runs = crate::runs::Runs::local(std::path::Path::new(&std::env::var("DOGLEG_LOGS").unwrap()));
        let (events, _) = runs.events();
        let sales = sales(&events);
        println!("{} sales, {} aUEC, {} SCU", sales.len(), sales.iter().map(|s| s.paid).sum::<i64>(), sales.iter().map(|s| s.scu).sum::<i64>());
        let mut places: BTreeMap<&str, usize> = BTreeMap::new();
        sales.iter().for_each(|s| *places.entry(&s.place).or_default() += 1);
        println!("{places:?}");
        let pays = pays(&events);
        println!("{} pays, {} aUEC, {} named, {} by number", pays.len(), pays.iter().map(|p| p.paid).sum::<i64>(),
            pays.iter().filter(|p| p.title.is_some()).count(), pays.iter().filter(|p| !p.ids.is_empty()).count());
        let levels = levels(&events);
        println!("{} levels from {:?} to {:?}", levels.len(), levels.first(), levels.last());
        for s in stock(&events) {
            println!("{} | {} | {}", s.name, s.place, s.largest);
        }
        println!("{} bytes", std::fs::metadata(".tools/runs-local.json").unwrap().len());
    }
}
