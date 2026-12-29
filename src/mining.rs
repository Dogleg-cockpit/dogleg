//! Mining tools: the rock and laser table, and refinery timers both displays share.
//! The game reports neither rocks nor running refinery orders, so the player
//! types what the cockpit or the terminal shows. Nothing here reaches the game.
use crate::{App, control::Access, fixed::Fixed};
use axum::{
    Json,
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{

    sync::{Arc, LazyLock},
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(test)]
use std::fs;

static TABLE: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(crate::tables::MINING).expect("valid mining table")
});
const MOST: usize = 20;
/// Longest timer: a week, in minutes.
const LONGEST: u32 = 7 * 24 * 60;

#[derive(Clone, Serialize, Deserialize)]
struct Order {
    id: u64,
    place: String,
    minutes: u32,
    /// Seconds since 1970 when the order is due.
    due: u64,
}
pub struct Orders {
    path: String,
    list: Mutex<Vec<Order>>,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
impl Orders {
    pub fn open(mock: bool) -> Self {
        Self::at(format!(".local/refinery-{}.json", if mock { "mock" } else { "live" }))
    }
    fn at(path: String) -> Self {
        let list = crate::store::get(&path);
        Self {
            path,
            list: Mutex::new(list),
        }
    }
    /// Change a copy, write it, and keep it only when the write worked.
    fn edit(&self, edit: &Edit) -> Result<(), StatusCode> {
        let mut list = self.list.lock().unwrap();
        let mut next = list.clone();
        match edit {
            Edit::Add { place, minutes } => {
                let words = place.split_whitespace().collect::<Vec<_>>().join(" ");
                if words.chars().count() > 40
                    || words.chars().any(char::is_control)
                    || !(1..=LONGEST).contains(minutes)
                {
                    return Err(StatusCode::BAD_REQUEST);
                }
                if next.len() >= MOST {
                    return Err(StatusCode::CONFLICT);
                }
                next.push(Order {
                    id: next.iter().map(|o| o.id).max().unwrap_or(0) + 1,
                    place: words,
                    minutes: *minutes,
                    due: now() + u64::from(*minutes) * 60,
                });
                next.sort_by_key(|o| o.due);
            }
            Edit::Remove { id } => next.retain(|o| o.id != *id),
        }
        let text = serde_json::to_vec(&next).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        crate::store::put(&self.path, text).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        *list = next;
        Ok(())
    }
    /// A timer for an order seen on the refinery's screen, unless there is one.
    pub fn follow(&self, place: &str, due: i64) {
        let left = due - crate::earnings::now();
        let known = |o: &Order| o.place == place && (o.due as i64 * 1000 - due).abs() <= 5 * 60_000;
        if left < 60_000 || self.list.lock().unwrap().iter().any(known) {
            return;
        }
        let _ = self.edit(&Edit::Add { place: place.into(), minutes: (left / 60_000) as u32 });
    }
    /// Seconds left instead of a time of day, so a tablet with a wrong clock
    /// still counts down right.
    pub fn view(&self) -> Value {
        let at = now();
        self.list
            .lock()
            .unwrap()
            .iter()
            .map(|o| json!({"id":o.id,"place":o.place,"minutes":o.minutes,"left":o.due.saturating_sub(at)}))
            .collect()
    }
}
/// The rocks and gems a scan can tell apart, with their numbers.
pub fn rocks() -> Value {
    json!({"rocks":TABLE["rocks"],"gems":TABLE["gems"],"clusters":TABLE["clusters"]})
}
/// What a scan number most likely is, such as "Iron × 4". Only cluster sizes
/// the game makes count, as in public/mining.js.
pub fn name(number: u32) -> Option<String> {
    let count = |signature: &Value| {
        let signature = signature.as_u64().filter(|n| *n > 0)?;
        (u64::from(number) % signature == 0).then_some(u64::from(number) / signature)
    };
    let mut best: Option<(u64, String)> = None;
    let mut offer = |rank: u64, count: u64, name: &Value, tail: &str| {
        if best.as_ref().is_none_or(|b| rank + count < b.0) {
            let name = name.as_str().unwrap_or_default();
            best = Some((rank + count, format!("{name}{tail} × {count}")));
        }
    };
    for rock in TABLE["rocks"].as_array()? {
        let cluster = &TABLE["clusters"][rock["rarity"].as_str()?];
        let usual = |n: &u64| {
            (*n == 1 && cluster["chance"].as_f64() < Some(100.))
                || cluster["sizes"].as_array().is_some_and(|s| s.iter().any(|x| x == *n))
        };
        if let Some(n) = count(&rock["signature"]).filter(usual) {
            offer(0, n, &rock["name"], "");
        }
        if let Some(n) = count(&rock["small"]).filter(usual) {
            offer(50, n, &rock["name"], " (small)");
        }
    }
    for gem in TABLE["gems"].as_array()? {
        if let Some(n) = count(&gem["signature"]).filter(|n| (1..=6).contains(n)) {
            offer(0, n, &gem["name"], "");
        }
    }
    best.map(|b| b.1)
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    Add { place: String, minutes: u32 },
    Remove { id: u64 },
}
fn view(app: &App, access: &Access) -> Json<Value> {
    // Completions the game itself announced, for orders nobody timed.
    let done = app.contracts.refinery();
    Json(json!({"orders":app.mining.view(),"done":done,"control":access.control}))
}
pub async fn table(asked: HeaderMap) -> Response {
    static SENT: LazyLock<Fixed> = LazyLock::new(|| Fixed::of(&TABLE));
    SENT.answer(&asked)
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Json<Value> {
    view(&app, &access)
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    app.mining.edit(&edit)?;
    Ok(view(&app, &access))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn table_is_complete() {
        let len = |key: &str| TABLE[key].as_array().unwrap().len();
        assert!(len("rocks") >= 20 && len("lasers") >= 10 && len("modules") >= 20);
        for rock in TABLE["rocks"].as_array().unwrap() {
            assert!(rock["signature"].as_u64().unwrap() > 3000, "{rock}");
            assert!(TABLE["clusters"][rock["rarity"].as_str().unwrap()].is_object());
        }
        for laser in TABLE["lasers"].as_array().unwrap() {
            assert!(laser["power"].as_f64().unwrap() > 1000., "{laser}");
        }
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn scan_names() {
        assert_eq!(name(17080).unwrap(), "Iron × 4");
        assert_eq!(name(3170).unwrap(), "Quantainium × 1");
        assert_eq!(name(7080).unwrap(), "Beryl × 2");
        assert_eq!(name(42700), None);
        assert_eq!(name(17081), None);
        assert_eq!(name(0), None);
    }
    #[test]
    fn timers() {
        let path = std::env::temp_dir().join(format!("dogleg-refinery-{}.json", rand::random::<u64>()));
        let path = path.to_str().unwrap().to_owned();
        let orders = Orders::at(path.clone());
        let add = |place: &str, minutes| {
            orders.edit(&Edit::Add {
                place: place.into(),
                minutes,
            })
        };
        add("  ARC-L1   Wide Forest ", 90).unwrap();
        add("Levski", 5).unwrap();
        assert!(add("Levski", 0).is_err() && add("Levski", LONGEST + 1).is_err());
        assert!(add(&"x".repeat(41), 5).is_err());
        // The next one due leads, and a restart keeps both.
        let view = Orders::at(path.clone()).view();
        assert_eq!(view[0]["place"], "Levski");
        assert_eq!(view[1]["place"], "ARC-L1 Wide Forest");
        assert!((5390..=5400).contains(&view[1]["left"].as_u64().unwrap()));
        orders.edit(&Edit::Remove { id: 2 }).unwrap();
        assert_eq!(orders.view().as_array().unwrap().len(), 1);
        let _ = fs::remove_file(path);
    }
}
