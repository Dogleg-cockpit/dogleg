use crate::frame::{self, Sequence};
use sc_telemetry_proto::v1::{
    game_telemetry_service_client::GameTelemetryServiceClient as Client, *,
};
use serde_json::{Value, json};
use tokio::{
    sync::watch,
    time::{Duration, Instant, sleep, timeout},
};
use tonic::{Code, Request, Status, transport::Endpoint};
const WAIT: Duration = Duration::from_secs(4);
/// How long after a hit or missile warning the ship counts as under fire.
const UNDER_FIRE: Duration = Duration::from_secs(30);
#[derive(Clone)]
pub struct Feed {
    pub gate: std::sync::Arc<crate::keep::Mutex<crate::control::Gate>>,
    pub display: watch::Sender<Value>,
    pub actions: watch::Sender<Value>,
    pub simulated: bool,
    pub recorder: Option<crate::recorder::Recorder>,
    /// Vehicle named by the local game log for a seat the SDK leaves unidentified.
    pub seat: std::sync::Arc<crate::keep::Mutex<Option<crate::drivers::Hint>>>,
    /// The seat the game reports, by its own name. Empty on foot.
    pub chair: std::sync::Arc<crate::keep::Mutex<String>>,
    /// Where the local game log last put the helmet.
    pub helmet: std::sync::Arc<crate::keep::Mutex<crate::drivers::Helmet>>,
    /// Presses the player's own keyboard bindings. Off unless `main` sets it.
    pub bridge: std::sync::Arc<crate::bridge::Bridge>,
    /// The balance over a play session, for the earnings report.
    pub earnings: std::sync::Arc<crate::earnings::Ledger>,
    /// What each ship was left with, for the check on taking its seat.
    pub check: std::sync::Arc<crate::preflight::Check>,
    /// Fuel left as time and distance.
    pub range: std::sync::Arc<crate::range::Range>,
    /// When to leave quantum travel for a spot with no marker.
    pub exit: std::sync::Arc<crate::spots::Exit>,
    /// The target of a jump the game does not name, worked out by the star map.
    pub aim: std::sync::Arc<crate::keep::Mutex<Option<String>>>,
    /// Deaths and crashes from the game log, and the memory watch.
    pub incidents: std::sync::Arc<crate::incidents::Incidents>,
    /// The game's frame rate over time.
    pub rates: std::sync::Arc<crate::rates::Rates>,
    /// Players on the shard and on the server, as last read off the screen.
    pub crowd: std::sync::Arc<crate::keep::Mutex<Option<Crowd>>>,
}
/// How many players the game's debug text named, and when.
pub struct Crowd {
    pub shard: u32,
    pub server: u32,
    /// The shard it was read on. On another one the counts say nothing.
    pub id: String,
    pub at: i64,
}
/// How long the counts stay up after the text is gone, in milliseconds.
const CROWD: i64 = 5 * 60_000;
impl Crowd {
    /// For the footer, with the age in seconds.
    fn view(&self, shard: &Value, now: i64) -> Option<Value> {
        let age = now.saturating_sub(self.at).max(0);
        (*shard == self.id.as_str() && age <= CROWD)
            .then(|| json!({"shard":self.shard,"server":self.server,"age":age / 1000}))
    }
}
fn catalog(list: ListTriggerableActionsResponse) -> Vec<Value> {
    list.actions
        .into_iter()
        .map(|x| json!({"id":x.action_name,"category":x.category,"holdable":x.holdable}))
        .collect()
}
/// Name the seat from the local log when the game reports an occupant but no
/// vehicle identity. Readings stay absent. Returns whether the hint applied.
pub(crate) fn identify(
    f: &TelemetryStreamResponse,
    data: &mut Value,
    hint: Option<&crate::drivers::Hint>,
) -> bool {
    let Some(hint) = hint else { return false };
    let reported = f
        .vehicle
        .as_ref()
        .and_then(|v| v.state.as_ref())
        .is_some_and(|s| !s.class_name.is_empty() || !s.name.is_empty());
    let foot = data["movement"] == "On foot" || data["movement"] == "EVA";
    if reported
        || foot
        || f.actor.as_ref().and_then(|a| a.state.as_ref()).is_none()
        || f.game.as_ref().map(|g| g.state) != Some(3)
    {
        return false;
    }
    data["ship"] = json!(hint.ship);
    data["vehicleClass"] = json!(hint.class);
    if hint.kind > 0 {
        data["vehicleType"] = json!(hint.kind);
    }
    data["identity"] = json!("log");
    true
}
/// Opt-in diagnostics: one line per change in what the game reports for the seat.
fn trace(line: &str) {
    note(".local/seat-trace.txt", line);
}
/// Adds one line with the time to a small text file, dropping its oldest half
/// when it grows past 64 KB.
pub fn note(file: &str, line: &str) {
    // The whole file is written each time, so two at once would lose a line.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let now = time::OffsetDateTime::now_utc();
    let mut text = std::fs::read_to_string(file).unwrap_or_default();
    if text.len() > 64 * 1024 {
        let cut = text.len() - 32 * 1024;
        // Counted in bytes: the cut may fall inside a letter of several.
        let rest = &text.as_bytes()[cut..];
        let start = rest.iter().position(|b| *b == b'\n').map_or(text.len(), |i| cut + i + 1);
        text.drain(..start);
    }
    text.push_str(&format!(
        "{:02}:{:02}:{:02}Z {line}\n",
        now.hour(),
        now.minute(),
        now.second()
    ));
    let _ = std::fs::write(file, text);
}
impl Feed {
    pub fn new(simulated: bool) -> Self {
        Self {
            recorder: None,
            earnings: std::sync::Arc::new(crate::earnings::Ledger::open(true)),
            check: std::sync::Arc::new(crate::preflight::Check::open(true)),
            range: std::sync::Arc::new(crate::range::Range::open(true)),
            exit: std::sync::Arc::new(crate::spots::Exit::open(true)),
            incidents: std::sync::Arc::new(crate::incidents::Incidents::open(true)),
            rates: std::sync::Arc::new(crate::rates::Rates::sample()),
            crowd: Default::default(),
            seat: Default::default(),
            aim: Default::default(),
            chair: Default::default(),
            // The simulator starts with the helmet on, so its key shows the hold.
            helmet: std::sync::Arc::new(crate::keep::Mutex::new(crate::drivers::Helmet {
                at: simulated.then_some("worn"),
                ..Default::default()
            })),
            bridge: std::sync::Arc::new(crate::bridge::Bridge::off(Default::default())),
            gate: Default::default(),
            display: watch::channel(json!({"status":"Connecting","mock":simulated})).0,
            actions: watch::channel(Value::Null).0,
            simulated,
        }
    }
    fn clear(&self, state: &str) {
        *self.gate.lock().unwrap() = Default::default();
        tracing::info!(state, "telemetry");
        if !self.simulated && std::env::var_os("DOGLEG_CHECK").is_some() {
            let _ = std::fs::write(".local/check.txt", state);
        }
        self.actions.send_replace(Value::Null);
        self.display
            .send_replace(json!({"status":state,"mock":self.simulated}));
    }
    /// `run`, started again when it stops on a fault of its own. Without this
    /// the displays would keep the last reading as if it were live.
    pub async fn watch(self, uri: String, secret: String) {
        loop {
            let run = tokio::spawn(self.clone().run(uri.clone(), secret.clone()));
            if run.await.is_ok() {
                return;
            }
            tracing::error!("The telemetry reader stopped on a fault and starts again");
            self.display.send_replace(
                json!({"status":"Dogleg fault. Restart it on the gaming PC if this stays","mock":self.simulated}),
            );
            sleep(Duration::from_secs(3)).await;
        }
    }
    pub async fn run(self, uri: String, secret: String) {
        loop {
            let result = self.session(&uri, &secret).await;
            self.rates.end();
            if let Some(log) = &self.recorder {
                log.end();
            }
            *self.gate.lock().unwrap() = Default::default();
            let code = result.err().map(|e| e.code());
            if matches!(code, Some(Code::Unauthenticated | Code::PermissionDenied)) {
                self.clear("Authentication rejected");
                return;
            }
            if code == Some(Code::Unimplemented) {
                self.clear("Incompatible service");
                return;
            }
            if code == Some(Code::DeadlineExceeded) {
                self.clear("Stale")
            } else if !self.simulated || code.is_some() {
                self.clear("Disconnected")
            }
            if !self.simulated || code.is_some() {
                sleep(Duration::from_secs(3)).await
            }
        }
    }
    async fn session(&self, uri: &str, secret: &str) -> Result<(), Status> {
        let channel = Endpoint::from_shared(uri.to_owned())
            .map_err(|_| Status::invalid_argument("endpoint"))?
            .connect_timeout(WAIT)
            .connect()
            .await
            .map_err(|_| Status::unavailable("offline"))?;
        let mut token: tonic::metadata::AsciiMetadataValue = format!("Bearer {secret}")
            .parse()
            .map_err(|_| Status::unauthenticated("invalid format"))?;
        token.set_sensitive(true);
        let transport = (channel.clone(), token.clone());
        let mut client = Client::with_interceptor(channel, move |mut req: Request<()>| {
            req.metadata_mut().insert("authorization", token.clone());
            Ok(req)
        });
        let actions = timeout(
            WAIT,
            client.list_triggerable_actions(ListTriggerableActionsRequest {}),
        )
        .await;
        match actions {
            Ok(Ok(list)) => {
                let items = catalog(list.into_inner());
                if !self.simulated && std::env::var_os("DOGLEG_CHECK").is_some() {
                    let _ = std::fs::write(".local/allowlist.json", json!(items).to_string());
                }
                self.actions.send_replace(json!(items));
            }
            Ok(Err(e)) if e.code() == Code::Unauthenticated => return Err(e),
            _ => {
                self.actions.send_replace(Value::Null);
                tracing::warn!("action list unavailable");
            }
        }
        let mut stream = timeout(WAIT, client.telemetry_stream(TelemetryStreamRequest {}))
            .await
            .map_err(|_| Status::deadline_exceeded("stream"))??
            .into_inner();
        self.gate
            .lock()
            .unwrap()
            .connect(transport.0, transport.1, &self.actions.borrow());
        let mut seq = Sequence::default();
        // Shown in the status footer as the time since the game link came up.
        let begun = Instant::now();
        let mut pulses = [None, None];
        let mut fire: Option<Instant> = None;
        let mut travel: Option<Instant> = None;
        let mut last_ship = Value::Null;
        let mut fresh = Instant::now();
        let mut last_check = String::new();
        let mut last_trace = String::new();
        let mut last_alerts = String::new();
        let mut fuel = frame::Fuel::default();
        let mut last_route = String::new();
        let mut levels = crate::supplies::Levels::default();
        let mut relist = Instant::now();
        // Whether the bridge has a key to press, looked up off the frame path.
        let mut bridged = (false, None::<Instant>);
        while let Some(f) = timeout(WAIT, stream.message())
            .await
            .map_err(|_| Status::deadline_exceeded("frame"))??
        {
            let n = f
                .header
                .as_ref()
                .ok_or_else(|| Status::data_loss("header"))?
                .sequence;
            let mut data = frame::view(&f);
            // Before recording, so a tank that reads empty with the engines
            // off is not saved as a drained one.
            fuel.apply(&mut data);
            if let Some(log) = &self.recorder {
                log.capture(&f, &data, n);
            }
            if !seq.observe(n) {
                if fresh.elapsed() > WAIT {
                    return Err(Status::deadline_exceeded("frozen"));
                }
                self.display
                    .send_modify(|v| v["duplicates"] = json!(seq.duplicates));
                continue;
            }
            fresh = Instant::now();
            self.earnings.observe(
                data["balance"].as_i64(),
                f.game.as_ref().is_some_and(|g| g.state == 3),
                crate::earnings::now(),
            );
            let playing = f.game.as_ref().is_some_and(|g| g.state == 3);
            self.earnings
                .work(data["operator"].as_i64(), playing, crate::earnings::now());
            self.earnings.ship(&data, n, crate::earnings::now());
            // To learn how far a drink or a meal lifts these.
            for line in levels.observe(&data, crate::earnings::now()) {
                if !self.simulated {
                    note(".local/vitals-trace.txt", &line);
                }
            }
            let foot = data["movement"] == "On foot" || data["movement"] == "EVA";
            let actor = f.actor.as_ref().and_then(|a| a.state.as_ref());
            *self.chair.lock().unwrap() = actor.map(|a| a.seat_name.clone()).unwrap_or_default();
            // After recording, so a log-named seat never starts or credits a flight.
            let hint = self.seat.lock().unwrap().clone();
            let logged = identify(&f, &mut data, hint.as_ref());
            let state = match f.game.as_ref().map(|x| x.state) {
                Some(1) => "Menu",
                Some(2) => "Loading",
                Some(3) if foot => {
                    if data["movement"] == "EVA" {
                        "EVA"
                    } else {
                        "On foot"
                    }
                }
                Some(3) if f.vehicle.is_none() && !logged => "No vehicle",
                Some(3) => "Connected",
                _ => "Unknown state",
            };
            if let Some(crowd) = &*self.crowd.lock().unwrap() {
                data["crowd"] = json!(crowd.view(&data["shard"], crate::earnings::now()));
            }
            self.rates.observe(&data, state, crate::earnings::now(), crate::rates::eyes());
            // Preserve brief warning pulses across the slower tablet snapshot polls.
            if state != "Connected" || last_ship != data["ship"] || !data["warnings"].is_object() {
                pulses = [None, None];
                fire = None;
                travel = None;
                last_ship = data["ship"].clone();
            }
            if state == "Connected" && data["warnings"].is_object() {
                for (slot, name) in pulses.iter_mut().zip(["hit", "missile"]) {
                    if matches!(data["warnings"][name].as_i64(), Some(3..=6)) {
                        *slot = Some((Instant::now(), data["warnings"][name].clone()));
                        fire = Some(Instant::now());
                    } else if let Some((at, level)) = slot.as_ref() {
                        if at.elapsed() < Duration::from_secs(1) {
                            data["warnings"][name] = level.clone();
                        }
                    }
                }
                // The seat's operator mode is "combat" by default in SCM, so it
                // says nothing about a fight. A recent hit or missile does.
                data["underFire"] = json!(fire.is_some_and(|at| at.elapsed() < UNDER_FIRE));
                // The game reports "idle" for about two seconds between travel
                // and cooldown while the thruster light is still flashing.
                if data["jumpState"] == 4 {
                    travel = Some(Instant::now());
                } else if travel.is_some_and(|at| at.elapsed() < Duration::from_secs(6))
                    && let Some(quiet) = data["quiet"].as_object_mut()
                {
                    quiet
                        .entry("thrusters")
                        .or_insert_with(|| json!("quantum exit"));
                }
            }
            // Apart from the game's own name, which the star map learns from.
            if matches!(data["jumpState"].as_i64(), Some(3 | 4))
                && data["dest"].as_str().is_none_or(str::is_empty)
            {
                data["aim"] = json!(*self.aim.lock().unwrap());
            }
            if state == "Connected"
                && let Some(card) = self.check.observe(&data, crate::earnings::now())
            {
                data["preflight"] = card;
            }
            if state == "Connected"
                && let Some(left) = self.range.observe(&data, crate::earnings::now())
            {
                data["range"] = left;
            }
            if state == "Connected"
                && let Some(exit) = self.exit.observe(&data, crate::earnings::now())
            {
                data["exit"] = exit;
            }
            if matches!(state, "Connected" | "On foot" | "EVA" | "No vehicle") {
                self.incidents.observe(&data, crate::earnings::now());
            }
            for e in f.events.iter().flat_map(|e| &e.events) {
                use crate::incidents::Moment;
                // Frames can be skipped, and these with them. The log fills in.
                if !self.simulated {
                    note(".local/events-trace.txt", &format!("{:?} in state {state}", e.r#type()));
                }
                match e.r#type() {
                    game_event::GameEventType::ActorDowned => self.incidents.moment(Moment::Down, &data, crate::earnings::now()),
                    game_event::GameEventType::ActorDead => self.incidents.moment(Moment::Dead, &data, crate::earnings::now()),
                    _ => {}
                }
            }
            // Some seats, such as the Ursa driver's, come with no vehicle frame.
            // Keys stay available there and the game decides what each seat accepts.
            let menu = f.game.as_ref().is_none_or(|g| g.menu_open);
            let seated = data["movement"] == "Seated";
            let vehicle = f.vehicle.as_ref().and_then(|v| v.state.as_ref());
            let active = matches!(state, "Connected" | "On foot" | "EVA" | "No vehicle")
                && !menu
                && (foot || vehicle.is_some() || seated || logged);
            if foot && let Some(at) = self.helmet.lock().unwrap().known() {
                data["helmet"] = json!(at);
            }
            if bridged
                .1
                .is_none_or(|at| at.elapsed() > Duration::from_secs(3))
            {
                bridged = (self.bridge.ready(), Some(Instant::now()));
            }
            let (ticket, listed) = {
                let mut gate = self.gate.lock().unwrap();
                (gate.frame(&data, active, bridged.0), gate.listed())
            };
            // The list is read once per connection. Ask again while it is empty.
            if listed == 0 && relist.elapsed() > Duration::from_secs(10) {
                relist = Instant::now();
                let (feed, mut again) = (self.clone(), client.clone());
                tokio::spawn(async move {
                    let reply = timeout(
                        WAIT,
                        again.list_triggerable_actions(ListTriggerableActionsRequest {}),
                    )
                    .await;
                    if let Ok(Ok(list)) = reply {
                        let items = json!(catalog(list.into_inner()));
                        if items.as_array().is_some_and(|a| !a.is_empty()) {
                            feed.gate.lock().unwrap().allow(&items);
                            feed.actions.send_replace(items);
                        }
                    }
                });
            }
            let hold = if ticket.is_some() {
                None
            } else if state == "Menu" || state == "Loading" || state == "Unknown state" {
                Some("The game is not in play.")
            } else if menu {
                Some("Close the game menu.")
            } else if listed == 0 && !bridged.0 {
                Some("The game has not listed any actions yet.")
            } else {
                Some("The game reports no seat or vehicle.")
            };
            if !self.simulated && std::env::var_os("DOGLEG_CHECK").is_some() {
                let fields = ["ship", "speed", "faces", "fps", "shard"]
                    .into_iter()
                    .filter(|k| !data[*k].is_null() && data[*k] != "" && data[*k] != json!([]))
                    .collect::<Vec<_>>();
                let check = format!("{state} | available: {}", fields.join(", "));
                if check != last_check {
                    let _ = std::fs::write(".local/check.txt", &check);
                    last_check = check;
                }
                let actor = f.actor.as_ref().and_then(|a| a.state.as_ref());
                let line = format!(
                    "{state} | movement={} role={} seat={:?} operator={} | vehicle={} type={} flight={} health={} | log={} | keys={} actions={listed} menu={menu} | guns={}",
                    data["movement"],
                    data["role"],
                    actor.map(|a| a.seat_name.as_str()).unwrap_or(""),
                    data["operator"],
                    match (&f.vehicle, vehicle) {
                        (None, _) => "none".to_owned(),
                        (Some(_), None) => "empty".to_owned(),
                        (_, Some(v)) => format!("{:?}", v.class_name),
                    },
                    vehicle.map_or(0, |v| v.r#type),
                    vehicle.is_some_and(|v| v.flight.is_some()),
                    vehicle.is_some_and(|v| v.health.is_some()),
                    hint.as_ref().map_or("none", |h| h.class.as_str()),
                    ticket.is_some(),
                    data["pilotWeapons"],
                );
                if line != last_trace {
                    trace(&line);
                    last_trace = line;
                }
                // Which warning lights each flight mode sets, to tune the alert rules.
                if let Some(panel) = data["warnings"].as_object() {
                    let lit = panel
                        .iter()
                        .filter(|(k, v)| {
                            !matches!(k.as_str(), "hit" | "missile" | "proximity")
                                && matches!(v.as_i64(), Some(2..=6))
                        })
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect::<Vec<_>>();
                    let shield = match data["shield"].as_f64() {
                        None => "none",
                        Some(x) if x <= 0. => "0",
                        Some(x) if x < 0.3 => "low",
                        Some(_) => "ok",
                    };
                    let line = format!(
                        "alerts | mode={} operator={} jump={} landed={} shield={shield} weaponsPower={} engines={} h2={} fire={} | lit: {} | quiet={}",
                        data["mode"],
                        data["operator"],
                        data["jumpState"],
                        data["landed"],
                        data["weaponsPower"],
                        data["engines"],
                        match data["h2"].as_f64() {
                            None => "none",
                            Some(x) if x <= 0. => "0",
                            Some(x) if x < 0.25 => "low",
                            Some(_) => "ok",
                        },
                        data["underFire"],
                        if lit.is_empty() {
                            "none".to_owned()
                        } else {
                            lit.join(" ")
                        },
                        data["quiet"],
                    );
                    if line != last_alerts {
                        trace(&line);
                        last_alerts = line;
                    }
                }
                // Which route readings the game sends in each drive state. The
                // balance is noted as known or not, never as a figure.
                let sent = |k: &str| if data[k].is_null() { "no" } else { "yes" };
                let line = format!(
                    "route | jump={} dest={} eta={} distance={} balance={} shardName={}",
                    data["jumpState"],
                    data["dest"],
                    sent("eta"),
                    sent("distance"),
                    sent("balance"),
                    data["shardName"],
                );
                if line != last_route {
                    trace(&line);
                    last_route = line;
                }
            }
            self.display.send_replace(json!({"status":state,"mock":self.simulated,"ticket":ticket,"hold":hold,"sequence":n,"gaps":seq.gaps,"duplicates":seq.duplicates,"session":begun.elapsed().as_secs(),"data":data}));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_of_players_go_with_the_shard_and_with_time() {
        let c = Crowd { shard: 551, server: 80, id: "a".into(), at: 1000 };
        assert_eq!(c.view(&json!("a"), 31_000), Some(json!({"shard":551,"server":80,"age":30})));
        assert_eq!(c.view(&json!("b"), 31_000), None);
        assert_eq!(c.view(&Value::Null, 31_000), None);
        assert_eq!(c.view(&json!("a"), 1001 + CROWD), None);
    }
    use sc_telemetry_mock::MockServer;
    #[test]
    fn a_long_trace_is_cut_between_lines() {
        let file = std::env::temp_dir().join(format!("dogleg-note-{}.txt", rand::random::<u64>()));
        let file = file.to_str().unwrap();
        // Rock lines carry a letter of two bytes, at every place a cut can fall.
        for pad in 0..3 {
            std::fs::write(file, "x".repeat(pad) + &"Quartz × 2\n".repeat(7000)).unwrap();
            note(file, "last");
            let text = std::fs::read_to_string(file).unwrap();
            assert!(text.len() < 40 * 1024 && text.starts_with("Quartz") && text.ends_with("last\n"));
        }
        std::fs::remove_file(file).unwrap();
    }
    #[tokio::test]
    async fn recorder_stream() {
        use crate::recorder::{Recorder, Request};
        let mock = MockServer::builder()
            .frames([frame::demo(1), frame::demo(1), frame::demo(4)])
            .interval(Duration::from_millis(30))
            .passphrase("test")
            .end_stream()
            .start()
            .await;
        let mut feed = Feed::new(true);
        let rec = Recorder::start(":memory:", Default::default(), "test".into(), None).unwrap();
        feed.recorder = Some(rec.clone());
        let cmd = |op: &str, id| Request { op: op.into(), id };
        assert_eq!(rec.ask(cmd("status", None)).await.unwrap()["armed"], false);
        rec.ask(cmd("arm", None)).await.unwrap();
        feed.session(&mock.uri(), "test").await.unwrap();
        rec.ask(cmd("mark", None)).await.unwrap();
        rec.ask(cmd("stop", None)).await.unwrap();
        let list = rec.ask(cmd("list", None)).await.unwrap();
        let first = &list["sessions"][0];
        assert_eq!(first["count"], 3);
        assert_eq!(first["duplicates"], 1);
        assert_eq!(first["gaps"], 2);
        let id = first["id"].as_i64();
        let page = rec.ask(cmd("read", id)).await.unwrap();
        assert_eq!(page["frames"][2]["seq"], 4);
        assert_eq!(page["markers"], json!([2]));
        for k in [
            "ticket",
            "shard",
            "mission",
            "location",
            "giver",
            "objective",
        ] {
            assert!(page["frames"][0].get(k).is_none())
        }
        rec.ask(cmd("delete", id)).await.unwrap();
        assert!(rec.ask(cmd("read", id)).await.is_err());
        assert!(mock.counters().trigger_calls.is_empty());
    }
    #[tokio::test]
    async fn automatic_ship_capture() {
        use crate::recorder::{Recorder, Request};
        let cmd = |op: &str| Request {
            op: op.into(),
            id: None,
        };
        let mut frames: Vec<_> = (1..=9).map(frame::demo).collect();
        frames[0].vehicle = None;
        frames[3]
            .actor
            .as_mut()
            .unwrap()
            .state
            .as_mut()
            .unwrap()
            .locomotion = ActorLocomotionState::OnFoot as i32;
        frames[4]
            .vehicle
            .as_mut()
            .unwrap()
            .state
            .as_mut()
            .unwrap()
            .r#type = 2;
        frames[7].vehicle = None;
        frames[8].game.as_mut().unwrap().state = 2;
        let mock = MockServer::builder()
            .frames(frames)
            .interval(Duration::from_millis(30))
            .passphrase("test")
            .end_stream()
            .start()
            .await;
        let rec = Recorder::start(":memory:", Default::default(), "test".into(), None).unwrap();
        let mut feed = Feed::new(true);
        feed.recorder = Some(rec.clone());
        rec.ask(cmd("auto")).await.unwrap();
        feed.session(&mock.uri(), "test").await.unwrap();
        let list = rec.ask(cmd("list")).await.unwrap();
        assert_eq!(list["automatic"], true);
        assert_eq!(list["armed"], true);
        assert!(list["active"].is_null());
        let rows = list["sessions"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r["closed"] == 1 && r["count"] == 2));
        assert!(mock.counters().trigger_calls.is_empty());
    }
    #[tokio::test]
    async fn official_stream() {
        let mock = MockServer::builder()
            .frames([frame::demo(1), frame::demo(3)])
            .interval(Duration::from_millis(10))
            .actions([("v_lights", "test")])
            .passphrase("test")
            .end_stream()
            .start()
            .await;
        let feed = Feed::new(false);
        assert_eq!(
            feed.session(&mock.uri(), "wrong").await.unwrap_err().code(),
            Code::Unauthenticated
        );
        feed.session(&mock.uri(), "test").await.unwrap();
        let v = feed.display.borrow();
        assert_eq!(v["gaps"], 1);
        assert_eq!(v["data"]["faces"].as_array().unwrap().len(), 4);
        assert_eq!(feed.actions.borrow()[0]["id"], "v_lights");
        assert!(mock.counters().trigger_calls.is_empty());
    }
    fn seated(n: u64) -> TelemetryStreamResponse {
        let mut f = frame::demo(n);
        f.vehicle = None;
        f.weapons = None;
        let actor = f.actor.as_mut().unwrap().state.as_mut().unwrap();
        actor.locomotion = ActorLocomotionState::Seated as i32;
        actor.operator_mode = None;
        f
    }
    #[test]
    fn log_named_seat() {
        let hint = crate::drivers::Hint {
            ship: "RSI Ursa Medivac".into(),
            class: "RSI_Ursa_Medivac".into(),
            kind: 2,
        };
        // The game's own vehicle identity always wins.
        let ship = frame::demo(1);
        let mut data = frame::view(&ship);
        assert!(!identify(&ship, &mut data, Some(&hint)));
        assert_eq!(data["vehicleClass"], "RSI_Aurora_Mk2");
        let f = seated(1);
        let mut data = frame::view(&f);
        assert!(!identify(&f, &mut data, None));
        assert!(data["ship"].is_null());
        assert!(identify(&f, &mut data, Some(&hint)));
        assert_eq!(data["ship"], "RSI Ursa Medivac");
        assert_eq!(data["vehicleClass"], "RSI_Ursa_Medivac");
        assert_eq!(data["vehicleType"], 2);
        assert_eq!(data["identity"], "log");
        // Naming the seat invents no readings.
        for k in ["lights", "health", "landed", "boost", "h2", "speed"] {
            assert!(data[k].is_null(), "{k}");
        }
        let mut walking = seated(1);
        walking
            .actor
            .as_mut()
            .unwrap()
            .state
            .as_mut()
            .unwrap()
            .locomotion = ActorLocomotionState::OnFoot as i32;
        let mut data = frame::view(&walking);
        assert!(!identify(&walking, &mut data, Some(&hint)));
        let mut menu = seated(1);
        menu.game.as_mut().unwrap().state = 1;
        let mut data = frame::view(&menu);
        assert!(!identify(&menu, &mut data, Some(&hint)));
    }
    #[tokio::test]
    async fn seat_without_vehicle_frame() {
        let mock = MockServer::builder()
            .frames((1..=400).map(seated))
            .interval(Duration::from_millis(30))
            .actions([("v_lights", "lights_controller")])
            .passphrase("test")
            .start()
            .await;
        let feed = Feed::new(false);
        let mut rx = feed.display.subscribe();
        let task = tokio::spawn(feed.clone().run(mock.uri(), "test".into()));
        // Keys work in a seat the game leaves unnamed.
        timeout(
            Duration::from_secs(3),
            rx.wait_for(|f| f["ticket"].is_string()),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(rx.borrow()["status"], "No vehicle");
        assert!(rx.borrow()["hold"].is_null());
        assert!(rx.borrow()["data"]["ship"].is_null());
        // The driver log names it without restarting the stream.
        *feed.seat.lock().unwrap() = Some(crate::drivers::Hint {
            ship: "RSI Ursa Medivac".into(),
            class: "RSI_Ursa_Medivac".into(),
            kind: 2,
        });
        timeout(
            Duration::from_secs(3),
            rx.wait_for(|f| f["status"] == "Connected" && f["ticket"].is_string()),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(rx.borrow()["data"]["ship"], "RSI Ursa Medivac");
        assert_eq!(rx.borrow()["data"]["identity"], "log");
        *feed.seat.lock().unwrap() = None;
        timeout(
            Duration::from_secs(3),
            rx.wait_for(|f| f["status"] == "No vehicle"),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(mock.counters().trigger_calls.is_empty());
        task.abort();
    }
    #[tokio::test]
    async fn late_action_list() {
        // An empty list at connect explains the pause instead of leaving it silent.
        let mock = MockServer::builder()
            .frames((1..=100).map(frame::demo))
            .interval(Duration::from_millis(30))
            .passphrase("test")
            .start()
            .await;
        let feed = Feed::new(false);
        let mut rx = feed.display.subscribe();
        let task = tokio::spawn(feed.clone().run(mock.uri(), "test".into()));
        timeout(
            Duration::from_secs(3),
            rx.wait_for(|f| f["status"] == "Connected"),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(rx.borrow()["ticket"].is_null());
        assert_eq!(
            rx.borrow()["hold"],
            "The game has not listed any actions yet."
        );
        task.abort();
    }
    #[tokio::test]
    async fn reconnect_and_stale() {
        let mock = MockServer::builder()
            .frames([frame::demo(1)])
            .hang()
            .start()
            .await;
        let feed = Feed::new(false);
        let mut rx = feed.display.subscribe();
        let task = tokio::spawn(feed.run(mock.uri(), "test".into()));
        for state in ["Connected", "Stale", "Connected"] {
            timeout(
                Duration::from_secs(6),
                rx.wait_for(|v| v["status"] == state),
            )
            .await
            .unwrap()
            .unwrap();
        }
        task.abort();
    }
}
