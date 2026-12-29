//! The load: refined goods of mining and salvage runs that wait to be hauled
//! and sold, how full they make a ship, what they are worth and how many more
//! runs would fill it. Every step from the refinery to the ship is said here.
//! Goods and runs come from Jobs, cargo space from the game
//! files through holds.json, prices from the shared price list.
use crate::{App, control::Access, earnings, jobs::{Craft, To}, prices};
use axum::{Json, extract::{Extension, State}, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{collections::BTreeMap, fs, sync::{Arc, LazyLock}};

#[derive(Deserialize)]
struct Holds {
    /// Name and SCU, by the ship's class.
    ships: BTreeMap<String, (String, i64)>,
}
static HOLDS: LazyLock<Holds> = LazyLock::new(|| serde_json::from_str(crate::tables::HOLDS).expect("valid holds"));
/// The ship to plan with until another is picked.
const USUAL: &str = "CRUS_Starlifter_C2";

pub struct Load {
    path: Option<String>,
    ship: Mutex<String>,
}
impl Load {
    pub fn open(mock: bool) -> Self {
        Self::at((!mock).then(|| ".local/load-live.json".into()))
    }
    fn at(path: Option<String>) -> Self {
        let kept = path.as_ref().and_then(|p| fs::read(p).ok()).and_then(|b| serde_json::from_slice::<String>(&b).ok());
        let ship = kept.filter(|c| HOLDS.ships.contains_key(c)).unwrap_or_else(|| USUAL.into());
        Self { path, ship: Mutex::new(ship) }
    }
    fn pick(&self, class: String) -> Result<(), StatusCode> {
        if !HOLDS.ships.contains_key(&class) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let mut ship = self.ship.lock().unwrap();
        if let Some(path) = &self.path {
            prices::keep(path, &class).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        *ship = class;
        Ok(())
    }
}
/// Ships that carry cargo, each name once: the player's own first.
fn ships(own: &[(String, String)], picked: &str) -> Vec<Value> {
    let mut all: Vec<(bool, &str, &str, i64)> = vec![];
    // The shortest class of a name is the plain one.
    let mut list: Vec<_> = HOLDS.ships.iter().collect();
    list.sort_by_key(|(class, _)| (class.as_str() != picked, !own.iter().any(|o| o.1 == **class), class.len()));
    for (class, (name, scu)) in list {
        let mine = own.iter().any(|o| o.1 == *class);
        if !all.iter().any(|a| a.2 == name) {
            all.push((!mine, class, name, *scu));
        }
    }
    all.sort_by(|a, b| (a.0, a.2).cmp(&(b.0, b.2)));
    all.iter().map(|(other, class, name, scu)| json!({"class":class,"name":name,"scu":scu,"mine":!other})).collect()
}
fn answer(app: &Arc<App>) -> Result<Json<Value>, StatusCode> {
    // A build without the game's tables knows no ship to fill.
    let ship = app.load.ship.lock().unwrap().clone();
    let Some((name, scu)) = HOLDS.ships.get(&ship) else {
        return Err(StatusCode::NOT_FOUND);
    };
    prices::refresh(app);
    let at = earnings::now();
    let mut stock = app.feed.earnings.stock(at);
    // Prices for what is on board, or before that for everything there is.
    let boxes = |keys: &[&str]| -> Vec<(String, i64)> {
        let mut all: Vec<(String, i64)> = vec![];
        for g in keys.iter().flat_map(|k| stock[*k].as_array().into_iter().flatten()).flat_map(|l| l["goods"].as_array().into_iter().flatten()) {
            let (Some(name), Some(n)) = (g["name"].as_str(), g["amount"].as_i64()) else { continue };
            match all.iter_mut().find(|a| a.0 == name) {
                Some(a) => a.1 += n,
                None => all.push((name.into(), n)),
            }
        }
        all
    };
    let aboard = boxes(&["aboard"]);
    let goods = if aboard.is_empty() { boxes(&["orders", "storage"]) } else { aboard };
    let goods: Vec<(&str, i64)> = goods.iter().map(|g| (g.0.as_str(), g.1)).collect();
    stock["buyers"] = app.prices.buyers(&goods, at);
    stock["now"] = json!(at);
    stock["ship"] = json!({"class":ship,"name":name,"scu":scu});
    stock["ships"] = json!(ships(&app.hangar.models(), &ship));
    Ok(Json(stock))
}
pub async fn get(State(app): State<Arc<App>>, Extension(access): Extension<Access>) -> Result<Json<Value>, StatusCode> {
    // What the player sold and owns is theirs, as in Earnings.
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    answer(&app)
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    /// The ship to fill.
    Ship { class: String },
    /// An order was picked up.
    Take { order: u64, to: Target },
    /// Goods moved, all of them or this many hundredths of an SCU.
    Move {
        lot: u64,
        to: Target,
        #[serde(default)]
        amount: Option<u64>,
    },
    /// Goods from before.
    Add { name: String, amount: u64, place: String, to: Target },
    /// What an order gives that was never read, and the minutes it still takes.
    Order { fee: i64, name: String, amount: u64, minutes: i64 },
    /// The run an order is from.
    Run { order: u64, job: Option<u64> },
    Undo,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Storage,
    /// The picked ship.
    Ship,
    Gone,
}
pub async fn post(State(app): State<Arc<App>>, Extension(access): Extension<Access>, Json(edit): Json<Edit>) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let at = earnings::now();
    let ship = app.load.ship.lock().unwrap().clone();
    let to = |t: Target| match t {
        Target::Storage => To::Storage,
        Target::Gone => To::Gone,
        Target::Ship => To::Ship(Craft { ship: HOLDS.ships.get(&ship).map_or(ship.clone(), |s| s.0.clone()), class: ship.clone() }),
    };
    let book = &app.feed.earnings;
    match edit {
        Edit::Ship { class } => app.load.pick(class)?,
        Edit::Take { order, to: t } => book.restock(|b| b.collect(order, to(t), at))?,
        Edit::Move { lot, to: t, amount } => book.restock(|b| b.shift(lot, to(t), amount, at))?,
        Edit::Add { name, amount, place, to: t } => book.restock(|b| b.add(&name, amount, &place, to(t), at))?,
        Edit::Order { fee, name, amount, minutes } => book.restock(|b| b.typed(fee, &name, amount, minutes.clamp(-1, 100_000) * 60_000, at))?,
        Edit::Run { order, job } => book.restock(|b| b.from_run(order, job, at))?,
        Edit::Undo => book.restock(|b| b.undo())?,
    }
    answer(&app)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn cargo_space_from_the_game() {
        // As the game's own ship page gives them.
        for (class, scu) in [("CRUS_Starlifter_C2", 696), ("DRAK_Caterpillar", 576), ("MISC_Hull_C", 4608), ("AEGS_Reclaimer", 420)] {
            assert_eq!(HOLDS.ships[class].1, scu, "{class}");
        }
        let own = [("Drake Corsair".into(), "DRAK_Corsair".into()), ("Drake Dragonfly".into(), "DRAK_Dragonfly".into())];
        let list = ships(&own, USUAL);
        assert_eq!((list[0]["class"].as_str(), list[0]["mine"].as_bool()), (Some("DRAK_Corsair"), Some(true)));
        assert!(list.iter().any(|s| s["class"] == USUAL) && list.iter().filter(|s| s["name"] == "Aegis Idris-P").count() == 1);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn keeps_the_ship() {
        let path = std::env::temp_dir().join(format!("dogleg-load-{}.json", rand::random::<u64>())).to_str().unwrap().to_owned();
        let load = Load::at(Some(path.clone()));
        assert_eq!(*load.ship.lock().unwrap(), USUAL);
        assert!(load.pick("NO_Ship".into()).is_err());
        load.pick("DRAK_Caterpillar".into()).unwrap();
        assert_eq!(*Load::at(Some(path.clone())).ship.lock().unwrap(), "DRAK_Caterpillar");
        fs::remove_file(path).unwrap();
    }
}
