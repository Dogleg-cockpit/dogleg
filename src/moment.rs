//! Whether this is a good moment to swap Dogleg for a newer build. The tray
//! app asks before it installs one. When unsure, the answer is no.
use crate::App;
use serde_json::Value;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// What the tray app reads from the server's output. Anything else is log.
pub const MARK: &str = "@dogleg ";
/// How long after the last sign of a fight a landed ship still counts as in one.
const FIGHT: Duration = Duration::from_secs(300);

/// Started by the tray app, which has no window to print into.
pub fn app() -> bool {
    std::env::var_os("DOGLEG_APP").is_some()
}
pub fn tell(message: Value) {
    use std::io::Write;
    // Not `println!`: a closed pipe must not stop the server.
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{MARK}{message}").and_then(|()| out.flush());
}

/// A shot fired, a hit, a missile warning or a decoy used.
#[derive(Default)]
struct Fight {
    decoys: [Option<i64>; 2],
    last: Option<Instant>,
}
impl Fight {
    fn observe(&mut self, d: &Value) {
        let now = ["decoy", "noise"].map(|k| d[k].as_i64());
        let used = now.iter().zip(&self.decoys).any(|(n, was)| matches!((n, was), (Some(n), Some(was)) if n < was));
        self.decoys = now;
        if used || d["underFire"] == true || d["gunfire"].as_f64().is_some_and(|g| g > 0.) {
            self.last = Some(Instant::now());
        }
    }
    fn recent(&self) -> bool {
        self.last.is_some_and(|at| at.elapsed() < FIGHT)
    }
}
/// Why not now, in the words the tray shows. Nothing means go ahead.
///
/// The game sends no "in combat". On foot it says nothing about weapons or
/// shots at all, so only an armistice zone, where weapons are off, counts as
/// quiet. In the air any moment may be a fight, a scan or the start of a jump.
fn wait(v: &Value, running: bool, fought: bool, scanning: bool) -> Option<&'static str> {
    if !running {
        return None;
    }
    let d = &v["data"];
    match v["status"].as_str().unwrap_or_default() {
        "Menu" | "Loading" => None,
        _ if scanning => Some("reading the inventory"),
        "On foot" | "EVA" | "No vehicle" if d["armistice"] == true => None,
        "On foot" | "EVA" => Some("on foot outside an armistice zone"),
        "No vehicle" => Some("in a seat outside an armistice zone"),
        "Connected" if matches!(d["jumpState"].as_i64(), Some(3..=5)) => Some("quantum jump"),
        "Connected" if fought => Some("a fight in the last five minutes"),
        "Connected" if d["landed"] == true => None,
        // The seconds after sitting down, and seats without readings.
        "Connected" if d["landed"].is_null() && d["armistice"] == true => None,
        "Connected" if d["landed"].is_null() => Some("no reading of the ship"),
        "Connected" => Some("in flight"),
        _ => Some("no reading from the game"),
    }
}
/// Tells the tray app once a second.
pub fn start(app: Arc<App>) {
    if !self::app() {
        return;
    }
    crate::keep::thread("tray app", move || {
        let mut fight = Fight::default();
        loop {
            let view = app.feed.display.borrow().clone();
            fight.observe(&view["data"]);
            // The simulator has no game to disturb.
            let running = !app.feed.simulated && crate::memory::game().is_some();
            let why = wait(&view, running, fight.recent(), app.scan.busy());
            tell(serde_json::json!({"moment":{"wait":why,"status":view["status"],"game":running}}));
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn seen(status: &str, data: Value) -> Option<&'static str> {
        wait(&json!({"status":status,"data":data}), true, false, false)
    }
    #[test]
    fn only_quiet_moments() {
        assert_eq!(seen("Menu", json!({})), None);
        assert_eq!(seen("On foot", json!({"armistice":true})), None);
        assert!(seen("On foot", json!({"armistice":false})).is_some());
        // No reading of the zone is not a quiet zone.
        assert!(seen("On foot", json!({"armistice":null})).is_some());
        assert!(seen("EVA", json!({})).is_some());
        assert_eq!(seen("Connected", json!({"landed":true,"armistice":false})), None);
        // In the air an armistice zone does not help: a jump may start there.
        assert_eq!(seen("Connected", json!({"landed":false,"armistice":true})), Some("in flight"));
        for jump in 3..=5 {
            assert_eq!(seen("Connected", json!({"landed":true,"jumpState":jump})), Some("quantum jump"));
        }
        assert!(seen("Connected", json!({"landed":null})).is_some());
        for status in ["Disconnected", "Stale", "Connecting", "Unknown state", ""] {
            assert!(seen(status, json!({"landed":true,"armistice":true})).is_some(), "{status}");
        }
        let parked = json!({"status":"Connected","data":{"landed":true}});
        assert!(wait(&parked, true, true, false).is_some());
        assert!(wait(&parked, true, false, true).is_some());
        // With the game closed nothing can be disturbed.
        assert_eq!(wait(&json!({"status":"Disconnected"}), false, true, true), None);
    }
    #[test]
    fn signs_of_a_fight() {
        let mut fight = Fight::default();
        fight.observe(&json!({"decoy":40,"noise":2,"gunfire":0.0,"underFire":false}));
        fight.observe(&json!({"decoy":48,"noise":2}));
        assert!(!fight.recent());
        fight.observe(&json!({"decoy":47,"noise":2}));
        assert!(fight.recent());
        let mut fight = Fight::default();
        fight.observe(&json!({"gunfire":0.4}));
        assert!(fight.recent());
    }
}
