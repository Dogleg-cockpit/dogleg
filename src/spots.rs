//! Where ores are, and when to leave quantum travel for the Aaron Halo, the one
//! field without a marker. The game reports no position, only the distance left.
//! With both ends of the jump known from the game files, that gives the place:
//! jumps recorded on 24 Dec 2026 fit those positions to within 1300 km.
//! This only says when. The player leaves quantum travel.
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
    collections::VecDeque,
    sync::{Arc, LazyLock},
};

static TABLE: LazyLock<Value> = LazyLock::new(|| {
    let mut table: Value =
        serde_json::from_str(crate::tables::SPOTS).expect("valid spot table");
    let routes: serde_json::Map<String, Value> = PLACES
        .iter()
        .map(|p| (p.id.clone(), json!(best(p))))
        .collect();
    table["routes"] = Value::Object(routes);
    table["dense"] = json!(DENSE);
    table
});
static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| {
    let table: Value =
        serde_json::from_str(crate::tables::SPOTS).expect("valid spot table");
    serde_json::from_value(table["places"].clone()).expect("valid places")
});
/// Kilometers from the star to the middle of each band, from a player survey by
/// CaptSheppard, worked out again with today's positions. No source confirms
/// them for the current patch. The edges of the halo come from the game files.
const BANDS: [f64; 10] = [
    19.702e6, 19.857e6, 19.995e6, 20.168e6, 20.320e6, 20.471e6, 20.662e6, 20.881e6, 21.082e6,
    21.207e6,
];
/// The fifth band holds the most rocks, two and a half times the next one.
const DENSE: [f64; 2] = [20.230e6, 20.407e6];
/// The star blocks a jump at this distance, and planets at about this one.
const STAR: f64 = 730_800.;
const PLANET: f64 = 30_000.;
/// A ship still speeds up before this, and slows down after that.
const UNDERWAY: f64 = 2e6;
const SLOWING: f64 = 3e6;
/// The first distance may differ this much from the one between the markers.
const CLOSE: f64 = 50_000.;
/// Less than this left is an arrival, not an early exit.
const ARRIVED: f64 = 100_000.;
const TRAVELING: i64 = 4;
/// Milliseconds of samples the speed comes from.
const WINDOW: i64 = 1000;
/// Milliseconds the travel state has to stay away before a jump counts as
/// over, so one frame without it does not end the countdown.
const HOLD: i64 = 300;
/// With no distance for this long before the end, where the ship came out is
/// not known, and nothing is said or learned.
const STALE: i64 = 2000;
/// Seconds between the call and the exit, until the player's own are known.
const LEAD: f64 = 0.4;
const MOST: f64 = 4.;

#[derive(Clone, Deserialize)]
struct Place {
    id: String,
    name: String,
    pos: [f64; 3],
}
fn place(id: &str) -> Option<&'static Place> {
    PLACES.iter().find(|p| p.id == id)
}
impl Place {
    fn planet(&self) -> bool {
        self.id.len() == "stanton1".len() && self.id.starts_with("stanton")
    }
    fn moon(&self) -> bool {
        self.id.len() == "stanton1a".len() && self.id.starts_with("stanton")
    }
}
/// A jump through the halo. All in kilometers.
#[derive(Clone, Debug, Serialize)]
struct Route {
    to: String,
    length: f64,
    /// Distance left at the middle of the dense band.
    left: f64,
    /// How much of the way lies in the dense band.
    stay: f64,
}
fn span(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}
/// The point with this much of the way left.
fn at(from: &Place, to: &Place, left: f64) -> [f64; 3] {
    let part = left / span(&from.pos, &to.pos);
    std::array::from_fn(|i| to.pos[i] + (from.pos[i] - to.pos[i]) * part)
}
fn near(from: &Place, to: &Place, p: &[f64; 3]) -> f64 {
    let length = span(&from.pos, &to.pos);
    let along: f64 = (0..3)
        .map(|i| (p[i] - from.pos[i]) * (to.pos[i] - from.pos[i]))
        .sum::<f64>()
        / length;
    span(p, &at(from, to, length - along.clamp(0., length)))
}
fn route(from: &Place, to: &Place) -> Option<Route> {
    let length = span(&from.pos, &to.pos);
    if length <= UNDERWAY + SLOWING || near(from, to, &[0.; 3]) < STAR {
        return None;
    }
    if PLACES
        .iter()
        .any(|p| p.planet() && p.id != from.id && p.id != to.id && near(from, to, &p.pos) < PLANET)
    {
        return None;
    }
    // Where the way crosses a circle around the star, as distance flown.
    let u: [f64; 2] = std::array::from_fn(|i| (to.pos[i] - from.pos[i]) / length);
    let (a, b) = (
        u[0] * u[0] + u[1] * u[1],
        u[0] * from.pos[0] + u[1] * from.pos[1],
    );
    let cross = |r: f64| {
        let c = from.pos[0].powi(2) + from.pos[1].powi(2) - r * r;
        let root = (b * b - a * c).sqrt();
        (!root.is_nan()).then(|| ((-b - root) / a, (-b + root) / a))
    };
    let outer = cross(DENSE[1])?;
    let parts = match cross(DENSE[0]) {
        Some(inner) => vec![(outer.0, inner.0), (inner.1, outer.1)],
        None => vec![outer],
    };
    let half = edge("depth") / 2.;
    parts
        .into_iter()
        .map(|(s, e)| (s.max(UNDERWAY), e.min(length - SLOWING)))
        .filter(|(s, e)| e > s)
        .map(|(s, e)| Route {
            to: to.id.clone(),
            length: length.round(),
            left: (length - (s + e) / 2.).round(),
            stay: (e - s).round(),
        })
        .filter(|r| at(from, to, r.left)[2].abs() < half)
        .max_by(|x, y| x.stay.total_cmp(&y.stay))
}
/// A size of the halo: its inner and outer edge, and how thick it is.
fn edge(key: &str) -> f64 {
    static HALO: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str::<Value>(crate::tables::SPOTS).expect("valid spot table")
            ["halo"]
            .take()
    });
    HALO[key].as_f64().expect("halo size")
}
/// The jumps from here that stay in the dense band the longest.
fn best(from: &Place) -> Vec<Route> {
    let mut list: Vec<Route> = PLACES
        .iter()
        .filter(|p| p.id != from.id && !p.moon())
        .filter_map(|p| route(from, p))
        .collect();
    list.sort_by(|a, b| b.stay.total_cmp(&a.stay));
    list.truncate(6);
    list
}
/// What is at this distance from the star, and whether it is what was wanted.
fn describe(p: &[f64; 3]) -> (String, bool) {
    let r = p[0].hypot(p[1]);
    let far = |km: f64| format!("{:.0} thousand km", (km / 1000.).max(1.));
    if (DENSE[0]..=DENSE[1]).contains(&r) {
        return ("In the densest band of the Aaron Halo".into(), true);
    }
    let (inner, outer) = (edge("inner"), edge("outer"));
    if r < inner || r > outer {
        let (km, side) = if r < inner {
            (inner - r, "inside")
        } else {
            (r - outer, "outside")
        };
        return (format!("Missed the Aaron Halo, {} {side} it", far(km)), false);
    }
    let band = (0..BANDS.len())
        .min_by(|a, b| (BANDS[*a] - r).abs().total_cmp(&(BANDS[*b] - r).abs()))
        .unwrap_or(0);
    let km = if r < DENSE[0] {
        DENSE[0] - r
    } else {
        r - DENSE[1]
    };
    (
        format!(
            "In the Aaron Halo near band {}, {} from the densest band",
            band + 1,
            far(km)
        ),
        true,
    )
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Plan {
    from: String,
    to: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    plan: Option<Plan>,
    /// What the last exits took from the call on, in seconds.
    leads: VecDeque<f64>,
}
impl Book {
    fn lead(&self) -> f64 {
        let mut list: Vec<f64> = self.leads.iter().copied().collect();
        list.sort_by(f64::total_cmp);
        list.get(list.len() / 2).copied().unwrap_or(LEAD)
    }
}
#[derive(Default)]
struct Trip {
    /// Time and kilometers left.
    seen: VecDeque<(i64, f64)>,
    first: f64,
    speed: f64,
    /// When the travel state was first missing.
    gone: Option<i64>,
}
#[derive(Default)]
struct Inner {
    book: Book,
    trip: Option<Trip>,
    last: Value,
}
pub struct Exit {
    path: Option<String>,
    inner: Mutex<Inner>,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    Set { from: String, to: String },
    Clear,
}
impl Exit {
    pub fn open(mock: bool) -> Self {
        Self::at((!mock).then(|| ".local/exit-live.json".into()))
    }
    fn at(path: Option<String>) -> Self {
        let mut book: Book = path.as_ref().map(crate::store::get).unwrap_or_default();
        // A plan between places a patch took away could never count down.
        let known = |p: &Plan| place(&p.from).zip(place(&p.to)).and_then(|(a, b)| route(a, b)).is_some();
        if book.plan.as_ref().is_some_and(|p| !known(p)) {
            book.plan = None;
        }
        Self {
            path,
            inner: Mutex::new(Inner {
                book,
                ..Default::default()
            }),
        }
    }
    fn save(&self, book: &Book) -> Result<(), StatusCode> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let text = serde_json::to_vec(book).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        crate::store::put(path, text).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
    }
    fn edit(&self, edit: Edit) -> Result<(), StatusCode> {
        let inner = &mut *self.inner.lock().unwrap();
        let mut next = inner.book.clone();
        next.plan = match edit {
            Edit::Set { from, to } => {
                let ends = place(&from).zip(place(&to));
                ends.and_then(|(a, b)| route(a, b))
                    .ok_or(StatusCode::BAD_REQUEST)?;
                Some(Plan { from, to })
            }
            Edit::Clear => None,
        };
        self.save(&next)?;
        inner.book = next;
        inner.last = Value::Null;
        Ok(())
    }
    pub fn view(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        json!({"plan":inner.book.plan,"last":inner.last,"lead":inner.book.lead(),
            "learned":inner.book.leads.len()})
    }
    /// One frame from the pilot's seat. Gives what the displays count down.
    pub fn observe(&self, d: &Value, now: i64) -> Option<Value> {
        let inner = &mut *self.inner.lock().unwrap();
        let traveling = d["jumpState"].as_i64() == Some(TRAVELING);
        let left = d["distance"].as_f64().filter(|v| *v > 0.).map(|m| m / 1000.);
        let traveling = match &mut inner.trip {
            Some(trip) if traveling => {
                trip.gone = None;
                true
            }
            Some(trip) => now - *trip.gone.get_or_insert(now) < HOLD,
            None => traveling,
        };
        if inner.trip.is_none() && !traveling && inner.book.plan.is_none() {
            return shown(&inner.last, now);
        }
        if let (true, Some(left)) = (traveling, left) {
            let trip = inner.trip.get_or_insert_with(|| {
                inner.last = Value::Null;
                Trip {
                    first: left,
                    ..Default::default()
                }
            });
            // More left than before is another jump.
            if trip.seen.back().is_some_and(|s| left > s.1 + 1000.) {
                *trip = Trip {
                    first: left,
                    ..Default::default()
                };
            }
            trip.seen.push_back((now, left));
            while trip.seen.len() > 2 && now - trip.seen[1].0 >= WINDOW {
                trip.seen.pop_front();
            }
            let (t, far) = trip.seen[0];
            if now - t >= WINDOW / 2 {
                trip.speed = (far - left) / ((now - t) as f64 / 1000.);
            }
        }
        let Some(plan) = &inner.book.plan else {
            if !traveling {
                inner.trip = None;
            }
            return shown(&inner.last, now);
        };
        let (from, to) = place(&plan.from).zip(place(&plan.to))?;
        let route = route(from, to)?;
        let name = format!("{} to {}", from.name, to.name);
        let Some(trip) = &inner.trip else {
            return Some(json!({"state":"ready","route":name}));
        };
        let on = (trip.first - route.length).abs() < CLOSE;
        let left = trip.seen.back()?.1;
        if traveling {
            if !on {
                return Some(json!({"state":"off","route":name,
                    "jump":trip.first.round(),"length":route.length}));
            }
            let lead = inner.book.lead();
            // At crawling speed the time is anybody's guess.
            let s = (trip.speed > 1000.).then(|| (left - route.left) / trip.speed - lead);
            return Some(json!({"state":"on","route":name,"left":(left - route.left).round(),
                "s":s.map(|s| (s * 100.).round() / 100.)}));
        }
        // The jump is over: early, at its end, or it was another one.
        let speed = trip.speed;
        let stale = trip.seen.back().is_none_or(|s| now - s.0 > STALE);
        inner.trip = None;
        if !on || stale {
            return Some(json!({"state":"ready","route":name}));
        }
        let mut next = inner.book.clone();
        // The way back is just as long, so a plan counts once.
        next.plan = None;
        let (text, good) = if left < ARRIVED {
            (format!("Arrived at {} without an exit", to.name), false)
        } else {
            let (mut text, good) = describe(&at(from, to, left));
            let late = (route.left - left) / speed.max(1000.);
            if late.abs() < MOST {
                next.leads.push_back((next.lead() + late).clamp(0., MOST));
                while next.leads.len() > 5 {
                    next.leads.pop_front();
                }
                text += &format!(
                    ". {:.1} s {} the middle",
                    late.abs(),
                    if late < 0. { "before" } else { "after" }
                );
            }
            (text, good)
        };
        if self.path.is_some() {
            crate::feed::note(
                ".local/exit-trace.txt",
                &format!(
                    "{name} | target={:.0} left={left:.0} km speed={speed:.0} km/s lead={:.2} | {text}",
                    route.left,
                    inner.book.lead()
                ),
            );
        }
        let _ = self.save(&next);
        inner.book = next;
        inner.last = json!({"state":"done","at":now,"text":text,"good":good});
        Some(inner.last.clone())
    }
}
/// A result stays on the displays for a minute.
fn shown(last: &Value, now: i64) -> Option<Value> {
    last["at"]
        .as_i64()
        .is_some_and(|at| now - at < 60_000)
        .then(|| last.clone())
}

pub async fn table(asked: HeaderMap) -> Response {
    static SENT: LazyLock<Fixed> = LazyLock::new(|| Fixed::of(&TABLE));
    SENT.answer(&asked)
}
fn answer(app: &App, access: &Access) -> Json<Value> {
    let mut view = app.feed.exit.view();
    view["control"] = json!(access.control);
    Json(view)
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Json<Value> {
    answer(&app, &access)
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    app.feed.exit.edit(edit)?;
    Ok(answer(&app, &access))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn set(e: &Exit, from: &str, to: &str) -> Result<(), StatusCode> {
        e.edit(Edit::Set {
            from: from.into(),
            to: to.into(),
        })
    }
    fn frame(state: i64, km: Option<f64>) -> Value {
        json!({"jumpState":state,"distance":km.map(|k| k * 1000.)})
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn routes_cross_the_dense_band() {
        for from in PLACES.iter() {
            for r in best(from) {
                let to = place(&r.to).unwrap();
                let p = at(from, to, r.left);
                assert_eq!(describe(&p).0, "In the densest band of the Aaron Halo");
                assert!(near(from, to, &[0.; 3]) >= STAR && !to.moon());
                assert!(r.left >= SLOWING && r.length - r.left >= UNDERWAY);
            }
        }
        // Most starts have a jump, and the table carries them.
        let with = PLACES.iter().filter(|p| !best(p).is_empty()).count();
        assert!(with >= 30, "{with}");
        assert!(TABLE["routes"]["stanton2_l1"].as_array().unwrap().len() > 2);
        // Straight through the star, and never near the halo.
        let get = |a, b| route(place(a).unwrap(), place(b).unwrap());
        assert!(get("stanton1_l1", "stanton1_l3").is_none());
        assert!(get("stanton1", "stanton1_l4").is_none());
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn counts_down_and_learns() {
        let e = Exit::at(None);
        assert!(set(&e, "stanton1_l1", "stanton1_l3").is_err());
        assert!(set(&e, "nowhere", "stanton4").is_err());
        assert!(e.observe(&frame(2, None), 0).is_none());
        set(&e, "stanton2_l1", "stanton4").unwrap();
        assert_eq!(e.observe(&frame(2, None), 0).unwrap()["state"], "ready");
        let r = route(place("stanton2_l1").unwrap(), place("stanton4").unwrap()).unwrap();
        // Another jump first, such as the one to the start.
        for n in 0..40 {
            let v = e.observe(&frame(4, Some(9e6 - n as f64 * 1e4)), n * 50).unwrap();
            assert_eq!(v["state"], "off");
        }
        assert_eq!(e.observe(&frame(5, None), 3000).unwrap()["state"], "off");
        assert_eq!(e.observe(&frame(5, None), 3000 + HOLD).unwrap()["state"], "ready");
        // 200,000 km/s from the start on, with a sample every 50 ms.
        let speed = 200_000.;
        let left = |ms: i64| r.length - 800. - speed * ms as f64 / 1000.;
        let mut now = 0;
        let mut v = Value::Null;
        while left(now) > r.left {
            v = e.observe(&frame(4, Some(left(now))), 10_000 + now).unwrap();
            assert_eq!(v["state"], "on");
            if now >= WINDOW {
                let real = (left(now) - r.left) / speed;
                assert!((v["s"].as_f64().unwrap() + LEAD - real).abs() < 0.02, "{v}");
            }
            now += 50;
        }
        assert!(v["s"].as_f64().unwrap() < 0.);
        // The exit comes 0.3 s after the spot, so the next call is that much earlier.
        for _ in 0..5 {
            e.observe(&frame(4, Some(left(now))), 10_000 + now);
            now += 50;
        }
        // One frame without the travel state is not the end, and the next
        // sample goes on as before.
        assert_eq!(e.observe(&frame(2, None), 10_000 + now - 25).unwrap()["state"], "on");
        assert_eq!(e.observe(&frame(4, Some(left(now))), 10_000 + now).unwrap()["state"], "on");
        now += 50;
        e.observe(&frame(2, None), 10_000 + now);
        let v = e.observe(&frame(2, None), 10_000 + now + HOLD).unwrap();
        assert_eq!((&v["state"], &v["good"]), (&json!("done"), &json!(true)), "{v}");
        let view = e.view();
        assert!(view["plan"].is_null());
        assert!((view["lead"].as_f64().unwrap() - 0.7).abs() < 0.06, "{view}");
        assert!(e.observe(&frame(2, None), 10_000 + now + 30_000).is_some());
        assert!(e.observe(&frame(2, None), 10_000 + now + 90_000).is_none());
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn riding_to_the_end_teaches_nothing() {
        let e = Exit::at(None);
        set(&e, "stanton2_l1", "stanton4").unwrap();
        let r = route(place("stanton2_l1").unwrap(), place("stanton4").unwrap()).unwrap();
        for (n, left) in [r.length, r.length / 2., 10.].into_iter().enumerate() {
            e.observe(&frame(4, Some(left)), n as i64 * 60_000);
        }
        e.observe(&frame(4, Some(10.)), 179_900);
        e.observe(&frame(5, None), 180_000);
        let v = e.observe(&frame(5, None), 180_000 + HOLD).unwrap();
        assert_eq!((&v["good"], &e.view()["learned"]), (&json!(false), &json!(0)));
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_gap_in_the_readings_teaches_nothing() {
        let e = Exit::at(None);
        set(&e, "stanton2_l1", "stanton4").unwrap();
        let r = route(place("stanton2_l1").unwrap(), place("stanton4").unwrap()).unwrap();
        e.observe(&frame(4, Some(r.length)), 0);
        e.observe(&frame(4, Some(r.left + 1e5)), 50);
        // The pilot left the seat, and the frames came back after the jump.
        e.observe(&frame(2, None), 60_000);
        let v = e.observe(&frame(2, None), 60_000 + HOLD).unwrap();
        assert_eq!(v["state"], "ready");
        assert!(e.view()["plan"].is_object());
        assert_eq!(e.view()["learned"], 0);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn names_what_is_there() {
        assert_eq!(
            describe(&[20.1e6, 0., 0.]).0,
            "In the Aaron Halo near band 4, 130 thousand km from the densest band"
        );
        assert_eq!(
            describe(&[0., 22.3928e6, 0.]),
            ("Missed the Aaron Halo, 1000 thousand km outside it".into(), false)
        );
    }
}
