//! The check shown when the player takes the controls: fuel, hull, decoys and
//! what was left unrepaired. It compares the ship with how it was last seen.
//! The game does not say how many decoys fit, so the most seen stands in. It
//! gives no count of missiles or gun ammunition at all, only the missile mode.
use crate::earnings;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::collections::BTreeMap;

/// A seat left for longer than this counts as taken anew.
const AWAY: i64 = 10_000;
/// The first readings in a seat can be incomplete, so none is saved this early.
const SETTLE: i64 = 5_000;
/// How long the check stays up, without and with something to see to.
const SHORT: i64 = 20_000;
const LONG: i64 = 60_000;
/// The seat's operator mode for missiles.
const MISSILES: i64 = 5;
const STORES: [(&str, &str); 2] = [("decoy", "Decoys"), ("noise", "Noise")];

/// A ship as last seen from its pilot's seat.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Left {
    h2: Option<f64>,
    health: Option<f64>,
    stores: [Option<i64>; 2],
    /// The most seen of each, or the count after the last rearm.
    full: [Option<i64>; 2],
    /// Missile mode was on in the air since the check was last shown.
    missiles: bool,
}
struct Seat {
    class: String,
    since: i64,
    seen: i64,
    /// It stood landed when the player sat down.
    landed: bool,
    done: bool,
    /// It took off after standing landed.
    flown: bool,
    before: Option<Left>,
}
#[derive(Default)]
struct Inner {
    ships: BTreeMap<String, Left>,
    seat: Option<Seat>,
    dirty: bool,
}
pub struct Check {
    path: Option<String>,
    inner: Mutex<Inner>,
}
fn percent(v: f64) -> String {
    // Never rounded up to 100: a scratch is still a scratch.
    let v = (v.clamp(0., 1.) * 1000. + 1e-4).floor() / 10.;
    if v.fract() < 0.05 { format!("{v:.0}%") } else { format!("{v:.1}%") }
}
fn item(name: &str, value: String, note: &str, tone: &str) -> Value {
    json!({"name":name,"value":value,"note":note,"tone":tone})
}
fn fuel(name: &str, now: Option<f64>, last: Option<f64>, off: bool) -> Value {
    let tone = |v: f64| if v < 0.15 { "bad" } else if v < 0.5 { "warn" } else { "ok" };
    match (now, last) {
        (Some(v), _) => item(name, percent(v), if v < 0.5 { "Refuel before you go" } else { "" }, tone(v)),
        (None, Some(v)) if off => {
            let tone = if v < 0.5 { "warn" } else { "unknown" };
            item(name, percent(v), "Last seen. Engines off", tone)
        }
        (None, _) if off => item(name, "—".into(), "Shows once the engines run", "unknown"),
        _ => item(name, "—".into(), "Not reported", "unknown"),
    }
}
fn hull(now: Option<f64>, before: Option<f64>) -> Value {
    let Some(v) = now else {
        return item("Hull", "—".into(), "Not reported", "unknown");
    };
    if v >= 0.9995 {
        return item("Hull", "100%".into(), "", "ok");
    }
    let note = match before {
        Some(b) if v < b - 0.003 => format!("Was {} when you left it", percent(b)),
        Some(b) if v > b + 0.003 => "Only partly repaired".into(),
        Some(_) => "Still not repaired".into(),
        None => "Not repaired".into(),
    };
    item("Hull", percent(v), &note, if v < 0.7 { "bad" } else { "warn" })
}
/// System lights that stay on. With the engines off they say nothing.
fn systems(d: &Value) -> Option<Value> {
    if d["engines"] != true || !d["warnings"].is_object() {
        return None;
    }
    let names = [
        ("power", "Power"),
        ("thrusters", "Thrusters"),
        ("cooling", "Cooling"),
        ("radar", "Radar"),
        ("drive", "Quantum drive"),
    ];
    let lit: Vec<_> = names
        .iter()
        .filter(|(k, _)| d["quiet"][*k].is_null())
        .filter_map(|(k, name)| Some((*name, d["warnings"][*k].as_i64()?)))
        .filter(|(_, level)| (3..=6).contains(level))
        .collect();
    if lit.is_empty() {
        return Some(item("Systems", "OK".into(), "", "ok"));
    }
    let bad = lit.iter().any(|(_, level)| *level >= 5);
    let list = lit.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
    Some(item("Systems", list, "Warning light on", if bad { "bad" } else { "warn" }))
}
impl Check {
    pub fn open(mock: bool) -> Self {
        if mock {
            // The simulator's ship, as it was left on a made-up earlier flight.
            let left = Left {
                h2: Some(0.78),
                health: Some(1.),
                stores: [Some(60), Some(5)],
                full: [Some(60), Some(5)],
                missiles: true,
            };
            return Self {
                path: None,
                inner: Mutex::new(Inner {
                    ships: [("RSI_Aurora_Mk2".to_owned(), left)].into(),
                    ..Default::default()
                }),
            };
        }
        let path = ".local/preflight-live.dpapi".to_owned();
        Self {
            inner: Mutex::new(Inner {
                ships: earnings::load(&path),
                ..Default::default()
            }),
            path: Some(path),
        }
    }
    /// One frame from a seat. Gives the check while it should be on screen.
    pub fn observe(&self, d: &Value, at: i64) -> Option<Value> {
        let class = d["vehicleClass"].as_str().filter(|c| !c.is_empty())?;
        if d["role"] != 1 || !matches!(d["vehicleType"].as_i64(), Some(1..=3)) || d["identity"] == "log" {
            return None;
        }
        let landed = d["landed"].as_bool();
        let mut guard = self.inner.lock().unwrap();
        let inner = &mut *guard;
        let same = |s: &Seat| s.class == class && (0..=AWAY).contains(&(at - s.seen));
        if !inner.seat.as_ref().is_some_and(same) {
            inner.seat = Some(Seat {
                class: class.into(),
                since: at,
                seen: at,
                landed: landed == Some(true),
                done: false,
                flown: false,
                before: inner.ships.get(class).cloned(),
            });
        }
        let seat = inner.seat.as_mut()?;
        seat.seen = at;
        let level = |k: &str| d[k].as_f64().filter(|v| (0. ..=1.).contains(v));
        let (h2, health) = (level("h2"), level("health"));
        let stores = STORES.map(|(k, _)| d[k].as_i64());
        // The check has said its piece about the last flight. This is a new one.
        if seat.landed && landed == Some(false) && !seat.flown {
            seat.flown = true;
            if let Some(left) = inner.ships.get_mut(class) {
                left.missiles = false;
                inner.dirty = true;
            }
        }
        if at - seat.since >= SETTLE {
            if !inner.ships.contains_key(class) {
                inner.ships.insert(class.into(), Left::default());
            }
            let left = inner.ships.get_mut(class)?;
            left.h2 = h2.or(left.h2);
            left.health = health.or(left.health);
            left.missiles |= landed == Some(false) && d["operator"] == MISSILES;
            for n in 0..STORES.len() {
                let Some(count) = stores[n] else { continue };
                let more = left.stores[n].is_some_and(|old| count > old);
                // More on the ground is a rearm, which fills the ship as it is
                // now fitted. That also corrects a count from another fit.
                if left.full[n].is_none_or(|f| count > f) || more && landed == Some(true) {
                    left.full[n] = Some(count);
                }
                if more && landed == Some(true) {
                    left.missiles = false;
                }
                left.stores[n] = Some(count);
            }
            inner.dirty = true;
        }
        let before = seat.before.as_ref();
        if seat.landed && landed == Some(false) {
            seat.done = true;
        }
        if seat.done || at - seat.since > LONG {
            seat.done = true;
            return None;
        }
        let known = inner.ships.get(class);
        let off = d["engines"] != true;
        let mut items = vec![
            fuel("Hydrogen", h2, known.and_then(|l| l.h2), off),
            fuel("Quantum fuel", level("qt"), None, false),
            hull(health, before.and_then(|l| l.health)),
        ];
        for (n, (_, name)) in STORES.iter().enumerate() {
            let full = known.and_then(|l| l.full[n]);
            items.push(match (stores[n], full) {
                (None, None) => item(name, "—".into(), "Not reported", "unknown"),
                // Some ships carry none at all.
                (Some(0), Some(0) | None) => item(name, "0".into(), "None loaded", "unknown"),
                (None, Some(_)) => item(name, "—".into(), "No reading yet", "unknown"),
                (Some(0), _) => item(name, "0".into(), "None left", "bad"),
                (Some(v), Some(f)) if v < f => {
                    let low = v * 4 <= f * 3;
                    item(name, v.to_string(), &format!("Most seen: {f}"), if low { "warn" } else { "ok" })
                }
                (Some(v), _) => item(name, v.to_string(), "", "ok"),
            });
        }
        // Never left out, so a clean card does not read as a full rack. More
        // decoys or noise than before means the ship was rearmed.
        if d["guns"].is_array() || stores.iter().any(Option::is_some) {
            let rearmed = |l: &Left| (0..STORES.len()).any(|n| stores[n].zip(l.stores[n]).is_some_and(|(v, b)| v > b));
            items.push(if before.is_some_and(|l| l.missiles && !rearmed(l)) {
                item("Missiles, ammo", "Check".into(), "Missile mode used last flight", "warn")
            } else {
                item("Missiles, ammo", "—".into(), "No count from the game", "unknown")
            });
        }
        items.extend(systems(d));
        let issues = items.iter().filter(|i| i["tone"] == "warn" || i["tone"] == "bad").count();
        if issues == 0 && at - seat.since > SHORT {
            return None;
        }
        Some(json!({"id":seat.since,"ship":d["ship"],"issues":issues,"items":items}))
    }
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        // One save at a time, and the list free while the disk works.
        static SAVING: Mutex<()> = Mutex::new(());
        let _one = SAVING.lock().unwrap();
        let text = {
            let mut inner = self.inner.lock().unwrap();
            if !inner.dirty {
                return Ok(());
            }
            let text = serde_json::to_vec(&inner.ships)?;
            inner.dirty = false;
            text
        };
        earnings::store(path, text).inspect_err(|_| self.inner.lock().unwrap().dirty = true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check() -> Check {
        Check {
            path: None,
            inner: Default::default(),
        }
    }
    fn frame(landed: bool, h2: Option<f64>, health: f64, decoy: i64) -> Value {
        json!({"ship":"Titan","vehicleClass":"AEGS_Titan","vehicleType":1,"role":1,"landed":landed,
            "engines":h2.is_some(),"h2":h2,"qt":0.9,"health":health,"decoy":decoy,"noise":4})
    }
    /// The seat for that many seconds, one frame each.
    fn sit(c: &Check, from: i64, seconds: i64, f: &Value) -> Option<Value> {
        (0..=seconds).map(|n| c.observe(f, from + n * 1000)).last().flatten()
    }
    fn part<'a>(v: &'a Value, name: &str) -> (&'a str, &'a str, &'a str) {
        let i = v["items"].as_array().unwrap().iter().find(|i| i["name"] == name).unwrap();
        let s = |k: &str| i[k].as_str().unwrap();
        (s("value"), s("note"), s("tone"))
    }
    #[test]
    fn compares_with_the_last_flight() {
        let c = check();
        let first = sit(&c, 0, 10, &frame(true, Some(1.), 1., 24)).unwrap();
        assert_eq!(first["issues"], 0);
        assert_eq!(part(&first, "Hull"), ("100%", "", "ok"));
        // Takeoff takes it away, and landing does not bring it back.
        assert!(c.observe(&frame(false, Some(1.), 1., 24), 11_000).is_none());
        sit(&c, 12_000, 8, &frame(false, Some(0.8), 0.966, 6));
        assert!(sit(&c, 21_000, 3, &frame(true, Some(0.4), 0.966, 6)).is_none());
        // Back in the seat later, with the engines off.
        let back = c.observe(&frame(true, None, 0.966, 6), 900_000).unwrap();
        assert_eq!(back["issues"], 3);
        assert_eq!(part(&back, "Hydrogen"), ("40%", "Last seen. Engines off", "warn"));
        assert_eq!(part(&back, "Hull"), ("96.6%", "Still not repaired", "warn"));
        assert_eq!(part(&back, "Decoys"), ("6", "Most seen: 24", "warn"));
        assert_eq!(part(&back, "Noise").2, "ok");
        // It stays up with something to see to, but not for good.
        assert!(sit(&c, 901_000, 50, &frame(true, None, 0.966, 6)).is_some());
        assert!(c.observe(&frame(true, None, 0.966, 6), 961_000).is_none());
        // A rearm says what the ship holds now.
        sit(&c, 962_000, 2, &frame(true, None, 1., 20));
        let again = c.observe(&frame(true, Some(1.), 0.9, 20), 2_000_000).unwrap();
        assert_eq!(part(&again, "Decoys"), ("20", "", "ok"));
        assert_eq!(part(&again, "Hull").1, "Was 100% when you left it");
    }
    #[test]
    fn missiles_have_no_count() {
        let c = check();
        let at = |landed, operator: i64, decoy| {
            let mut f = frame(landed, Some(1.), 1., decoy);
            f["operator"] = json!(operator);
            f
        };
        let missiles = |v: &Value| part(v, "Missiles, ammo").2.to_owned();
        // Missile mode on the ground fires nothing.
        let v = sit(&c, 0, 10, &at(true, 5, 24)).unwrap();
        assert_eq!((missiles(&v).as_str(), v["issues"].as_i64()), ("unknown", Some(0)));
        // Used in the air, and landing in between changes nothing.
        sit(&c, 11_000, 5, &at(false, 5, 24));
        sit(&c, 17_000, 5, &at(true, 3, 24));
        sit(&c, 23_000, 5, &at(false, 3, 24));
        let v = sit(&c, 100_000, 8, &at(true, 3, 24)).unwrap();
        assert_eq!(part(&v, "Missiles, ammo"), ("Check", "Missile mode used last flight", "warn"));
        // Sitting down again without a flight still says it.
        let v = sit(&c, 200_000, 8, &at(true, 3, 24)).unwrap();
        assert_eq!(missiles(&v), "warn");
        // A flight without missiles, long after sitting down, ends it.
        sit(&c, 209_000, 70, &at(true, 3, 24));
        sit(&c, 280_000, 8, &at(false, 3, 20));
        let v = sit(&c, 400_000, 1, &at(true, 3, 20)).unwrap();
        assert_eq!(missiles(&v), "unknown");
        // So does a rearm, seen by the decoys.
        sit(&c, 402_000, 4, &at(true, 3, 20));
        sit(&c, 407_000, 8, &at(false, 5, 12));
        let v = c.observe(&at(true, 3, 24), 600_000).unwrap();
        assert_eq!(missiles(&v), "unknown");
        sit(&c, 601_000, 8, &at(true, 3, 24));
        let v = c.observe(&at(true, 3, 24), 800_000).unwrap();
        assert_eq!(missiles(&v), "unknown");
    }
    #[test]
    fn seats_and_unknowns() {
        let c = check();
        let mut f = frame(true, None, 0.9999, 0);
        let v = c.observe(&f, 0).unwrap();
        assert_eq!(part(&v, "Hydrogen"), ("—", "Shows once the engines run", "unknown"));
        assert_eq!(part(&v, "Hull").2, "ok");
        // Nothing wrong: gone after a moment.
        f["decoy"] = Value::Null;
        assert!(sit(&c, 1000, 18, &f).is_some());
        assert!(c.observe(&f, 21_000).is_none());
        // A frame or two without the ship is the same seat.
        assert!(c.observe(&f, 25_000).is_none());
        f["engines"] = json!(true);
        f["warnings"] = json!({"thrusters":4,"cooling":2,"drive":3});
        f["quiet"] = json!({"drive":"x"});
        let v = c.observe(&f, 60_000).unwrap();
        assert_eq!(part(&v, "Systems"), ("Thrusters", "Warning light on", "warn"));
        assert_eq!(part(&v, "Hydrogen").1, "Not reported");
        // Passengers and seats named from the log get none.
        f["role"] = json!(2);
        assert!(c.observe(&f, 100_000).is_none());
        assert_eq!((percent(0.99996), percent(0.5), percent(1.)), ("99.9%".into(), "50%".into(), "100%".into()));
    }
}
