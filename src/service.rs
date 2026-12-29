//! Ship maintenance, worked out. The game reports no refuel, repair or rearm and
//! no price for one. What it does report is a balance that drops, and a landed
//! ship with more fuel, hull or decoys than before. This file watches the ship.
use serde_json::Value;
use std::collections::HashMap;

const MINUTE: i64 = 60_000;
/// Longest time between two looks at a ship that still says when it was serviced.
const REACH: i64 = 45 * MINUTE;
/// Gains on one ship this close together are one visit.
const VISIT: i64 = 3 * MINUTE;
const MOST: usize = 50;
/// What is watched: the reading, what a gain means, and the least that counts.
const SIGNS: [(&str, &str, f64); 5] = [
    ("h2", "Hydrogen refuel", 0.01),
    ("qt", "Quantum refuel", 0.01),
    ("health", "Repair", 0.003),
    ("decoy", "Rearm", 0.5),
    ("noise", "Rearm", 0.5),
];

/// A ship that gained something while it stood landed, between two moments.
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub ship: String,
    pub class: String,
    pub what: Vec<&'static str>,
    pub from: i64,
    pub to: i64,
}
#[derive(Default)]
pub struct Watch {
    seen: HashMap<String, [Option<(f64, i64)>; SIGNS.len()]>,
    pub visits: Vec<Visit>,
}
impl Watch {
    /// One telemetry frame, from the pilot's seat only.
    pub fn observe(&mut self, d: &Value, at: i64) {
        let (Some(ship), Some(class)) = (d["ship"].as_str(), d["vehicleClass"].as_str()) else {
            return;
        };
        if class.is_empty() || d["role"] != 1 {
            return;
        }
        let landed = d["landed"] == true;
        if !self.seen.contains_key(class) {
            self.seen.insert(class.into(), Default::default());
        }
        let Some(seen) = self.seen.get_mut(class) else {
            return;
        };
        for (n, (key, what, least)) in SIGNS.iter().enumerate() {
            // With the engines off the tanks read zero or nothing at all.
            let Some(now) = d[*key].as_f64().filter(|v| *v > 0. || *least >= 0.5) else {
                continue;
            };
            let Some((before, last)) = seen[n] else {
                seen[n] = Some((now, at));
                continue;
            };
            if !landed || now <= before || at - last > REACH {
                seen[n] = Some((now, at));
            } else if now - before < *least {
                // A slow gain adds up from where it began.
                seen[n] = Some((before, at));
            } else {
                seen[n] = Some((now, at));
                let same = self
                    .visits
                    .iter_mut()
                    .rev()
                    .find(|v| v.class == class && last - v.to <= VISIT);
                if let Some(v) = same {
                    v.from = v.from.min(last);
                    v.to = at;
                    if !v.what.contains(what) {
                        v.what.push(what);
                    }
                } else {
                    self.visits.push(Visit {
                        ship: ship.into(),
                        class: class.into(),
                        what: vec![what],
                        from: last,
                        to: at,
                    });
                    if self.visits.len() > MOST {
                        self.visits.remove(0);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn frame(landed: bool, h2: f64, health: f64) -> Value {
        json!({"ship":"Prospector","vehicleClass":"MISC_Prospector","role":1,"landed":landed,"h2":h2,"health":health,"decoy":4})
    }
    #[test]
    fn gains_on_the_ground() {
        let mut w = Watch::default();
        w.observe(&frame(false, 0.9, 0.96), 0);
        // In the air a gain is no service.
        w.observe(&frame(false, 0.95, 0.99), 1000);
        w.observe(&frame(true, 0.9, 0.96), 2000);
        assert!(w.visits.is_empty());
        // The hull is seen at once, the tank when the engines start again.
        w.observe(&frame(true, 0., 1.), 60_000);
        w.observe(&frame(true, 0., 1.), 100_000);
        w.observe(&frame(true, 1., 1.), 120_000);
        assert_eq!(w.visits.len(), 1);
        let v = &w.visits[0];
        assert_eq!((v.from, v.to), (2000, 120_000));
        assert_eq!(v.what, ["Repair", "Hydrogen refuel"]);
        // Jitter is no gain, and a slow one adds up.
        for n in 1..=20 {
            w.observe(&frame(true, 1., 0.8 + 0.0002 * n as f64), 1_000_000 + n * 1000);
        }
        assert_eq!(w.visits.len(), 2);
        // Another ship, another seat and a ship not seen for hours say nothing.
        let mut other = frame(true, 1., 1.);
        other["role"] = json!(2);
        w.observe(&other, 1_100_000);
        w.observe(&frame(true, 1., 1.), 1_100_000 + REACH + 60_000);
        assert_eq!(w.visits.len(), 2);
        // Decoys can run out completely.
        let mut empty = frame(true, 1., 1.);
        empty["decoy"] = json!(0);
        w.observe(&empty, 5_000_000);
        w.observe(&frame(true, 1., 1.), 5_010_000);
        assert_eq!(w.visits[2].what, ["Rearm"]);
    }
}
