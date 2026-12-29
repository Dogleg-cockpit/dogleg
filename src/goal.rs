//! What the player saves for, how long that takes, and when rentals run out.
//! No price of a ship is on this PC, so the player types it.
use crate::{App, control::Access, earnings, incidents};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::sync::Arc;

const DAY: i64 = 86_400_000;
/// A rental that ran out stays on the page this long.
const OVER: i64 = DAY;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    name: String,
    price: i64,
    /// Rentals the player took off the list, by their time.
    hidden: Vec<i64>,
}
pub struct Goal {
    path: Option<String>,
    book: Mutex<Book>,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    Set { name: String, price: i64 },
    Clear,
    Hide { at: i64 },
}
impl Goal {
    pub fn open(mock: bool) -> Self {
        let path = (!mock).then(|| ".local/goal-live.dpapi".to_owned());
        let book = path.as_deref().map(earnings::load).unwrap_or_default();
        Self {
            path,
            book: Mutex::new(book),
        }
    }
    fn edit(&self, edit: Edit) -> Result<(), StatusCode> {
        let mut book = self.book.lock().unwrap();
        let mut next = book.clone();
        match edit {
            Edit::Set { name, price } => {
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                if name.is_empty()
                    || name.chars().count() > 80
                    || name.chars().any(char::is_control)
                    || !(1..=1000000000000).contains(&price)
                {
                    return Err(StatusCode::BAD_REQUEST);
                }
                (next.name, next.price) = (name, price);
            }
            Edit::Clear => (next.name, next.price) = Default::default(),
            Edit::Hide { at } => {
                next.hidden.push(at);
                let extra = next.hidden.len().saturating_sub(200);
                next.hidden.drain(..extra);
            }
        }
        if let Some(path) = &self.path {
            let text = serde_json::to_vec(&next).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            earnings::store(path, text).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        *book = next;
        Ok(())
    }
    fn view(
        &self,
        pace: &earnings::Pace,
        rentals: &[incidents::Rental],
        name: &dyn Fn(&str) -> String,
        now: i64,
    ) -> Value {
        let book = self.book.lock().unwrap();
        let goal = (book.price > 0).then(|| {
            let left = pace.balance.map(|b| (book.price - b).max(0));
            let hours = left
                .zip(pace.hourly)
                .filter(|(_, h)| *h >= 1.)
                .map(|(l, h)| l as f64 / h);
            json!({"name":book.name,"price":book.price,"left":left,"hours":hours})
        });
        // Renting a ship again replaces the term before it.
        let mut list: Vec<&incidents::Rental> = vec![];
        for r in rentals.iter().rev() {
            if !list.iter().any(|x| x.class == r.class) {
                list.push(r);
            }
        }
        let mut rents: Vec<Value> = list
            .into_iter()
            .filter(|r| !book.hidden.contains(&r.at) && r.at + r.days * DAY + OVER > now)
            .map(|r| {
                let ends = r.at + r.days * DAY;
                json!({"at":r.at,"ship":name(&r.class),"days":r.days,"price":r.price,"shop":r.shop,"ends":ends,"left":ends - now})
            })
            .collect();
        rents.sort_by_key(|r| r["ends"].as_i64());
        json!({"goal":goal,"balance":pace.balance,"hourly":pace.hourly.map(f64::round),
            "played":pace.played,"rentals":rents})
    }
}
fn answer(app: &App) -> Json<Value> {
    let name = |class: &str| incidents::ship(app, class);
    let pace = app.feed.earnings.pace(earnings::now());
    Json(
        app.goal
            .view(&pace, &app.feed.incidents.rentals(), &name, earnings::now()),
    )
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(answer(&app))
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    app.goal.edit(edit)?;
    Ok(answer(&app))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_to_the_next_ship() {
        let g = Goal::open(true);
        let set = |name: &str, price| {
            g.edit(Edit::Set {
                name: name.into(),
                price,
            })
        };
        assert!(set("", 5).is_err() && set("Polaris", 0).is_err() && set("a\u{7}b", 5).is_err());
        set("  Zeus   Mk II ", 10_000_000).unwrap();
        let pace = |balance, hourly| earnings::Pace {
            balance,
            hourly,
            played: 0,
        };
        let rent = |at, class: &str, days| incidents::Rental {
            at,
            class: class.into(),
            price: 1,
            days,
            shop: String::new(),
        };
        let now = 100 * DAY;
        let list = [
            rent(now - 9 * DAY, "OLD", 7),
            rent(now - 4 * DAY, "A", 1),
            rent(now - 3 * DAY, "A", 7),
            rent(now - DAY, "B", 1),
            rent(now - DAY, "C", 3),
        ];
        let see = |p: &earnings::Pace| g.view(p, &list, &|c| c.to_owned(), now);
        let v = see(&pace(Some(4_000_000), Some(500_000.)));
        assert_eq!(
            (v["goal"]["name"].as_str(), v["goal"]["hours"].as_f64()),
            (Some("Zeus Mk II"), Some(12.))
        );
        let ships: Vec<_> = v["rentals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["ship"].as_str().unwrap())
            .collect();
        assert_eq!(ships, ["B", "C", "A"]);
        g.edit(Edit::Hide { at: now - DAY }).unwrap();
        // No balance or no income gives no time, and enough money needs none.
        assert!(see(&pace(None, Some(1e6)))["goal"]["left"].is_null());
        assert!(see(&pace(Some(1), Some(-5.)))["goal"]["hours"].is_null());
        assert_eq!(see(&pace(Some(20_000_000), None))["goal"]["left"], 0);
        g.edit(Edit::Clear).unwrap();
        assert!(see(&pace(None, None))["goal"].is_null());
    }
}
