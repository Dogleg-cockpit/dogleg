//! How far the fuel goes. The game reports each tank as a share of full, never
//! an amount, a burn or a range. Hydrogen time comes from the last two minutes.
//! Quantum range is learned: recordings from 22 and 23 Dec 2026 show the tank
//! fall in step with the distance flown, at one rate for each ship.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    sync::LazyLock,
};

const GM: f64 = 1e9;
const WINDOW: i64 = 120_000;
/// Less than this says nothing about the burn.
const ENOUGH: i64 = 20_000;
/// A slower burn than ten hours a tank reads as none.
const IDLE: f64 = 1. / 36_000.;
/// Shorter trips are too coarse to learn from.
const TRIP: f64 = 0.9;
/// Hops around one planet are no measure for how many jumps are left.
const LONG: f64 = 5.;
const TRIPS: usize = 8;
const TRAVELING: i64 = 4;
/// A plotted route counts this long. Nobody waits longer to leave.
const PLOTTED: i64 = 30 * 60_000;
/// The size of each ship's quantum tank in SCU, by `scripts/tanks.mjs`.
static TANKS: LazyLock<HashMap<String, f64>> = LazyLock::new(|| {
    let list: HashMap<String, f64> = serde_json::from_str(crate::tables::TANKS).expect("tanks.json");
    list.into_iter().map(|(class, n)| (class.to_ascii_lowercase(), n)).collect()
});
/// A route the player plotted, with the fuel the game's log says it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub at: i64,
    pub class: String,
    /// In millionths of an SCU, as the log has it. Set beside the recorded
    /// jumps of December 2026 it lay within half a point of what the tank lost.
    pub fuel: f64,
}
impl Plan {
    fn share(&self) -> Option<f64> {
        TANKS.get(&self.class.to_ascii_lowercase()).map(|tank| self.fuel / 1e6 / tank)
    }
}

/// The latest long trips of one ship class, as gigameters and share of the tank.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Drive {
    trips: VecDeque<(f64, f64)>,
}
impl Drive {
    /// Share of the tank for one gigameter.
    fn rate(&self) -> Option<f64> {
        let (far, used) = self
            .trips
            .iter()
            .fold((0., 0.), |s, t| (s.0 + t.0, s.1 + t.1));
        (far > 0. && used > 0.).then(|| used / far)
    }
    fn usual(&self) -> Option<f64> {
        let (n, sum) = self
            .trips
            .iter()
            .filter(|t| t.0 >= LONG)
            .fold((0., 0.), |s, t| (s.0 + 1., s.1 + t.0));
        (n > 0.).then(|| sum / n)
    }
}
#[derive(Default)]
struct Inner {
    drives: BTreeMap<String, Drive>,
    class: String,
    h2: VecDeque<(i64, f64)>,
    /// Distance left and fuel at the start and the latest look of this trip.
    trip: Option<[(f64, f64); 2]>,
    plan: Option<Plan>,
    /// The route of a jump that was flown. The log still tells of it for a moment.
    flown: i64,
    dirty: bool,
}
pub struct Range {
    path: Option<String>,
    inner: Mutex<Inner>,
}
impl Range {
    pub fn open(mock: bool) -> Self {
        if mock {
            // A made-up trip, so the simulator has a range to show.
            let drive = Drive {
                trips: [(20., 0.11)].into(),
            };
            return Self {
                path: None,
                inner: Mutex::new(Inner {
                    drives: [("RSI_Aurora_Mk2".to_owned(), drive)].into(),
                    ..Default::default()
                }),
            };
        }
        Self::at(".local/range-live.json".into())
    }
    fn at(path: String) -> Self {
        let drives = crate::store::get(&path);
        Self {
            path: Some(path),
            inner: Mutex::new(Inner {
                drives,
                ..Default::default()
            }),
        }
    }
    /// The route plotted now, by the log, or none.
    pub fn plot(&self, plan: Option<Plan>) {
        let mut inner = self.inner.lock().unwrap();
        if plan.as_ref().is_none_or(|p| p.at > inner.flown) {
            inner.plan = plan;
        }
    }
    /// One frame from the pilot's seat. Gives what the displays show.
    pub fn observe(&self, d: &Value, at: i64) -> Option<Value> {
        let class = d["vehicleClass"].as_str().filter(|c| !c.is_empty())?;
        if d["role"] != 1 || d["identity"] == "log" {
            return None;
        }
        let inner = &mut *self.inner.lock().unwrap();
        if inner.class != class {
            inner.class = class.into();
            inner.h2.clear();
            inner.trip = None;
        }
        let level = |k: &str| d[k].as_f64().filter(|v| (0. ..=1.).contains(v));
        if let Some(now) = level("h2") {
            let (last, before) = inner.h2.back().copied().unwrap_or((0, now));
            // More than before is a refuel, and the old burn says nothing then.
            if now > before + 1e-4 || at < last || at - last > WINDOW {
                inner.h2.clear();
            }
            if inner.h2.is_empty() || at - last >= 1000 {
                inner.h2.push_back((at, now));
            }
            while inner.h2.front().is_some_and(|s| at - s.0 > WINDOW) {
                inner.h2.pop_front();
            }
        }
        let qt = level("qt");
        let left = d["distance"].as_f64().filter(|v| *v >= 0.).map(|v| v / GM);
        let traveling = d["jumpState"].as_i64() == Some(TRAVELING);
        if let (true, Some(left), Some(qt)) = (traveling, left, qt) {
            match &mut inner.trip {
                Some([_, last]) if left <= last.0 => *last = (left, qt),
                trip => *trip = Some([(left, qt); 2]),
            }
        } else if !traveling && let Some([from, to]) = inner.trip.take() {
            inner.plan = None;
            inner.flown = at;
            let (far, used) = (from.0 - to.0, from.1 - to.1);
            if far >= TRIP && used > 0. {
                let drive = inner.drives.entry(class.into()).or_default();
                drive.trips.push_back((far, used));
                while drive.trips.len() > TRIPS {
                    drive.trips.pop_front();
                }
                inner.dirty = true;
            }
        }
        let burn = match (inner.h2.front(), inner.h2.back()) {
            (Some(a), Some(b)) if b.0 - a.0 >= ENOUGH => {
                Some((a.1 - b.1) / ((b.0 - a.0) as f64 / 1000.))
            }
            _ => None,
        };
        let h2 = level("h2");
        let mut out = json!({
            "h2s":h2.zip(burn).filter(|(_, b)| *b > IDLE).map(|(v, b)| (v / b).round()),
            "h2idle":h2.is_some() && burn.is_some_and(|b| b <= IDLE),
        });
        if let (Some(qt), Some(drive)) = (qt, inner.drives.get(class))
            && let Some(rate) = drive.rate()
        {
            out["far"] = json!((qt / rate * 10.).round() / 10.);
            if let Some(usual) = drive.usual() {
                out["jumps"] = json!((qt / rate / usual).floor());
                out["usual"] = json!((usual * 10.).round() / 10.);
            }
            if let Some(left) = left.filter(|_| traveling) {
                out["after"] = json!(qt - left * rate);
            }
        }
        let plan = inner.plan.as_ref().filter(|p| p.class.eq_ignore_ascii_case(class) && at - p.at < PLOTTED);
        if let (Some(qt), Some(need)) = (qt, plan.and_then(Plan::share)) {
            if !traveling {
                out["need"] = json!(need);
                out["then"] = json!(qt - need);
            } else if out["after"].is_null() && let Some([from, _]) = inner.trip {
                // A ship with no trip to learn from yet.
                out["after"] = json!(from.1 - need);
            }
        }
        Some(out)
    }
    pub fn save(&self) -> std::io::Result<()> {
        let mut inner = self.inner.lock().unwrap();
        let Some(path) = self.path.as_ref().filter(|_| inner.dirty) else {
            return Ok(());
        };
        let tmp = format!("{path}.tmp");
        fs::write(&tmp, serde_json::to_vec(&inner.drives)?)?;
        fs::rename(&tmp, path)?;
        inner.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn range() -> Range {
        Range {
            path: None,
            inner: Default::default(),
        }
    }
    fn seat(h2: Option<f64>, qt: f64, jump: i64, left: Option<f64>) -> Value {
        json!({"vehicleClass":"ANVL_Hornet_F7C_Mk2","role":1,"h2":h2,"qt":qt,"jumpState":jump,
            "distance":left.map(|g| g * GM)})
    }
    #[test]
    fn hydrogen_time() {
        let r = range();
        let mut out = Value::Null;
        for s in 0..=60 {
            out = r
                .observe(&seat(Some(0.5 - s as f64 * 0.0001), 1., 2, None), s * 1000)
                .unwrap();
            if s < 20 {
                assert!(out["h2s"].is_null() && out["h2idle"] == false);
            }
        }
        // 0.494 left at 0.0001 a second.
        assert_eq!(out["h2s"], 4940.);
        // Engines off: no reading, so no time either.
        assert!(r.observe(&seat(None, 1., 2, None), 61_000).unwrap()["h2s"].is_null());
        // A refuel starts over, and a steady tank is not burning.
        for s in 0..=130 {
            out = r
                .observe(&seat(Some(1.), 1., 2, None), 62_000 + s * 1000)
                .unwrap();
        }
        assert!(out["h2s"].is_null());
        assert_eq!(out["h2idle"], true);
        // Nobody else's seat.
        assert!(
            r.observe(&json!({"vehicleClass":"X_Y","role":2}), 0)
                .is_none()
        );
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn a_plotted_jump_says_what_it_takes() {
        let r = range();
        let plan = |at, class: &str, fuel| Some(Plan { at, class: class.into(), fuel });
        // A Clipper on 27 Dec 2026: 288,818 by the log, 28.78% of the tank by the telemetry.
        assert!((plan(0, "DRAK_Clipper_Collector_Military", 288_817.8).unwrap().share().unwrap() - 0.2878).abs() < 0.004);
        // The Hornet's tank holds 0.9 SCU.
        r.plot(plan(1000, "ANVL_Hornet_F7C_Mk2", 450_000.));
        let out = r.observe(&seat(None, 0.8, 2, None), 2000).unwrap();
        assert!((out["need"].as_f64().unwrap() - 0.5).abs() < 1e-9 && (out["then"].as_f64().unwrap() - 0.3).abs() < 1e-9);
        // Under way in a ship that has not shown its burn yet.
        let out = r.observe(&seat(None, 0.8, 4, Some(20.)), 3000).unwrap();
        assert!(out["need"].is_null() && (out["after"].as_f64().unwrap() - 0.3).abs() < 1e-9);
        r.observe(&seat(None, 0.3, 4, Some(0.)), 60_000);
        assert!(r.observe(&seat(None, 0.3, 5, None), 61_000).unwrap()["need"].is_null());
        // The log is read after the jump and still has the old route.
        r.plot(plan(1000, "ANVL_Hornet_F7C_Mk2", 450_000.));
        assert!(r.observe(&seat(None, 0.3, 2, None), 62_000).unwrap()["need"].is_null());
        // Too far, too old, and another ship's.
        r.plot(plan(70_000, "ANVL_Hornet_F7C_Mk2", 450_000.));
        assert!(r.observe(&seat(None, 0.3, 2, None), 71_000).unwrap()["then"].as_f64().unwrap() < 0.);
        assert!(r.observe(&seat(None, 0.3, 2, None), 70_000 + PLOTTED).unwrap()["need"].is_null());
        r.plot(plan(80_000, "DRAK_Corsair", 450_000.));
        assert!(r.observe(&seat(None, 0.3, 2, None), 81_000).unwrap()["need"].is_null());
    }
    #[test]
    fn learns_the_drive() {
        let r = range();
        // The real figures of a Hornet trip on 23 Dec 2026.
        let (from, to, all) = (0.9939977526664734, 0.8973322510719299, 17.447409135209602);
        assert!(r.observe(&seat(None, from, 2, None), 0).unwrap()["far"].is_null());
        for n in 0..=100 {
            let part = n as f64 / 100.;
            r.observe(
                &seat(None, from - (from - to) * part, 4, Some(all * (1. - part))),
                n * 1000,
            );
        }
        let out = r.observe(&seat(None, to, 5, None), 102_000).unwrap();
        assert_eq!(
            (out["far"].as_f64(), out["usual"].as_f64()),
            (Some(162.), Some(17.4))
        );
        assert_eq!(out["jumps"], 9.);
        // The next trip shows what it leaves in the tank.
        let out = r
            .observe(&seat(None, to, 4, Some(11.0274)), 200_000)
            .unwrap();
        assert!((out["after"].as_f64().unwrap() - 0.83625).abs() < 0.001);
        // A hop around the planet teaches nothing.
        r.observe(&seat(None, to, 5, None), 201_000);
        r.observe(&seat(None, to, 4, Some(0.07)), 202_000);
        r.observe(&seat(None, to, 4, Some(0.)), 203_000);
        r.observe(&seat(None, to, 2, None), 204_000);
        assert_eq!(
            r.inner.lock().unwrap().drives["ANVL_Hornet_F7C_Mk2"]
                .trips
                .len(),
            1
        );
    }
}
