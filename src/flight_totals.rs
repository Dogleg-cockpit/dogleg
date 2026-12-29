//! Additive aircraft counters. Keep segment boundaries out of takeoff counts.
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Totals {
    pub segments: u64,
    pub airborne: u64,
    pub takeoffs: u64,
    pub landings: u64,
    pub jumps: u64,
    pub measured: u64,
    pub meters: f64,
}
impl Totals {
    pub fn add(&mut self, b: &Self) {
        self.segments += b.segments;
        self.airborne += b.airborne;
        self.takeoffs += b.takeoffs;
        self.landings += b.landings;
        self.jumps += b.jumps;
        self.measured += b.measured;
        self.meters += b.meters;
    }
    pub fn valid(&self) -> bool {
        [
            self.segments,
            self.airborne,
            self.takeoffs,
            self.landings,
            self.jumps,
            self.measured,
        ]
        .iter()
        .all(|n| *n < 1 << 52)
            && self.measured <= self.airborne
            && self.meters.is_finite()
            && self.meters >= 0.
    }
}
#[derive(Default)]
pub struct Counter {
    pub totals: Totals,
    prev: Option<(u64, u64, Option<bool>, Option<u64>, Option<f64>)>,
}
impl Counter {
    pub fn continuation(&self) -> Self {
        Self {
            prev: self.prev,
            totals: Default::default(),
        }
    }
    pub fn observe(&mut self, v: &Value, t: u64) {
        if v["role"] != 1 || v["vehicleType"] != 1 {
            self.prev = None;
            return;
        }
        let Some(n) = v["seq"].as_u64() else {
            return;
        };
        // The SDK numbers built frames. A 20 Hz stream can legitimately skip many IDs.
        // A repeated ID provides no new observation and must not advance the clock.
        if self.prev.is_some_and(|p| p.0 == n) {
            return;
        }
        let landed = v["landed"].as_bool();
        let qt = v["quantum"].as_u64().filter(|n| *n > 0);
        let speed = v["speed"].as_f64().filter(|s| *s >= 0.);
        let old = self.prev.replace((n, t, landed, qt, speed));
        let Some((seq, time, ground, quantum, velocity)) = old else {
            return;
        };
        let Some(dt) = t.checked_sub(time) else {
            return;
        };
        if n <= seq || dt > 1500 {
            return;
        }
        let s = &mut self.totals;
        if quantum.is_some_and(|q| q != 4) && qt == Some(4) {
            s.jumps += 1
        }
        match (ground, landed) {
            (Some(true), Some(false)) => s.takeoffs += 1,
            (Some(false), Some(true)) => s.landings += 1,
            (Some(false), Some(false)) => {
                s.airborne += dt;
                if let (Some(a), Some(b)) = (velocity, speed) {
                    s.measured += dt;
                    s.meters += (a + b) * dt as f64 / 2000.;
                }
            }
            _ => {}
        }
        if s.airborne > 0 || s.takeoffs + s.landings + s.jumps > 0 {
            s.segments = 1
        }
    }
}
#[test]
fn only_continuous_pilot_intervals() {
    let mut c = Counter::default();
    for (n, t, role, landed, q) in [
        (1, 0, 1, true, 1),
        (2, 100, 1, false, 1),
        (3, 600, 1, false, 4),
        (3, 600, 1, false, 4),
        (4, 700, 1, true, 1),
        (6, 800, 1, false, 1),
        (7, 900, 2, true, 1),
        (8, 1000, 1, false, 1),
        (9, 3000, 1, true, 1),
    ] {
        c.observe(&serde_json::json!({"vehicleType":1,"seq":n,"t":t,"role":role,"landed":landed,"quantum":q,"speed":120}),t);
    }
    assert_eq!(
        c.totals,
        Totals {
            segments: 1,
            airborne: 500,
            takeoffs: 2,
            landings: 1,
            jumps: 1,
            measured: 500,
            meters: 60.
        }
    );
}
