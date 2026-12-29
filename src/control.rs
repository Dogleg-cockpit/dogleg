//! Commands originate exclusively in the paired POST handler. No telemetry event dispatches one.
//! A command goes to the game's SDK when the game lists it. Otherwise, if it is a
//! keyboard bridge control, the same gate admits it and the bridge presses the
//! player's own key for it once.
use super::App;
use axum::{
    Json,
    extract::{Extension, RawQuery, State},
    http::StatusCode,
};
use sc_telemetry_proto::v1::{
    TriggerGameActionRequest, game_telemetry_service_client::GameTelemetryServiceClient as Client,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
use tonic::{Request, metadata::AsciiMetadataValue, transport::Channel};
pub static DECK: LazyLock<Value> = LazyLock::new(|| {
    let mut deck: Value =
        serde_json::from_str(include_str!("../deck.json")).expect("valid deck manifest");
    if !cfg!(feature = "keys") {
        without_bridge(&mut deck);
    }
    // Bridge controls join the catalog so pages and saved layouts can hold them.
    for spec in crate::bridge::CONTROLS["controls"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let id = spec["id"].as_str().expect("bridge control id");
        if deck["catalog"][id].is_null() {
            deck["catalog"][id] =
                json!({"label":spec["label"],"bridge":spec["press"],"group":spec["group"],"count":spec["count"]});
        }
    }
    deck
});

/// Without the keyboard bridge, a key that only the bridge can press would stay
/// on its page and never work. It gives its place to the game's own action that
/// comes closest ("sdk"), or leaves.
fn without_bridge(deck: &mut Value) {
    let mut names = serde_json::Map::new();
    let old = std::mem::take(&mut deck["catalog"]);
    let mut catalog = serde_json::Map::new();
    for (id, mut spec) in old.as_object().cloned().unwrap_or_default() {
        if spec["bridge"].is_null() {
            catalog.insert(id, spec);
        } else if let Some(sdk) = spec["sdk"].as_str().map(str::to_owned) {
            if let Some(spec) = spec.as_object_mut() {
                spec.remove("bridge");
                spec.remove("sdk");
            }
            catalog.insert(sdk.clone(), spec);
            names.insert(id, sdk.into());
        }
    }
    for page in deck["pages"].as_object_mut().into_iter().flat_map(|p| p.values_mut()) {
        for id in page.as_array_mut().into_iter().flatten() {
            if let Some(new) = id.as_str().and_then(|id| names.get(id)) {
                *id = new.clone();
            }
        }
    }
    deck["catalog"] = catalog.into();
    // A layout saved with the bridge shows the other action, not the other way.
    deck["renamed"] = names.into();
}

/// How long a guarded key is held, unless its catalog entry sets its own "hold".
const HOLD_MS: u64 = 2000;

#[derive(Clone)]
pub struct Access {
    pub expires: i64,
    pub session: String,
    pub control: bool,
}
pub async fn deck(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    RawQuery(query): RawQuery,
) -> Json<Value> {
    let list = app.feed.actions.borrow().clone();
    let mut available: Vec<_> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["id"].as_str())
        .filter(|id| DECK["catalog"].get(*id).is_some())
        .collect();
    // Keys the game does not list but the bridge can press. The file reads
    // behind this stay off the async workers.
    let bridge = app.feed.bridge.clone();
    let status = tokio::task::spawn_blocking(move || bridge.status())
        .await
        .unwrap_or_default();
    let mut bridged = serde_json::Map::new();
    for row in status["controls"].as_array().into_iter().flatten() {
        let Some(id) = row["id"].as_str() else {
            continue;
        };
        let Some(id) = DECK["catalog"]
            .as_object()
            .and_then(|catalog| catalog.get_key_value(id))
            .map(|(key, _)| key.as_str())
        else {
            continue;
        };
        if available.contains(&id) {
            continue;
        }
        if row["ready"] == true {
            available.push(id);
        }
        bridged.insert(id.to_owned(), json!({"keys":row["keys"],"reason":row["reason"]}));
    }
    // A deck that is already drawn asks again only for which keys work, every
    // few seconds on each display. It has the manifest, so that stays out.
    if query.as_deref() == Some("keys") {
        return Json(json!({"available":available,"bridge":bridged}));
    }
    Json(
        json!({"spec":&*DECK,"available":available,"bridge":bridged,"control":access.control,"hold":HOLD_MS}),
    )
}
#[derive(Default)]
pub struct Gate {
    connection: Option<(Channel, AsciiMetadataValue)>,
    allowed: HashSet<String>,
    context: String,
    foot: bool,
    /// Live readings a guarded key may depend on, such as where the helmet is.
    live: Value,
    tickets: VecDeque<(String, Instant)>,
    holds: HashMap<String, (String, String, Instant)>,
    recent: VecDeque<(String, Instant)>,
    last: Option<Instant>,
}
impl Gate {
    pub fn connect(&mut self, channel: Channel, token: AsciiMetadataValue, list: &Value) {
        *self = Self::default();
        self.allow(list);
        self.connection = Some((channel, token));
    }
    /// Replace the allowlist with the catalog actions the game currently lists.
    pub fn allow(&mut self, list: &Value) {
        self.allowed = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["id"].as_str())
            .filter(|id| DECK["catalog"].get(*id).is_some())
            .map(String::from)
            .collect();
    }
    pub fn listed(&self) -> usize {
        self.allowed.len()
    }
    /// `bridged` says the keyboard bridge has something to press, so keys can
    /// work before, or without, any action the game lists.
    pub fn frame(&mut self, data: &Value, active: bool, bridged: bool) -> Option<String> {
        self.foot = data["movement"] == "On foot" || data["movement"] == "EVA";
        self.live = json!({"helmet":data["helmet"]});
        let context = if active {
            json!([
                data["movement"],
                data["ship"],
                data["operator"],
                data["mode"],
                data["role"]
            ])
            .to_string()
        } else {
            String::new()
        };
        if self.context != context {
            self.context = context;
            self.tickets.clear();
            self.holds.clear()
        }
        if !active || (self.allowed.is_empty() && !bridged) {
            return None;
        }
        let ticket = format!("{:032x}", rand::random::<u128>());
        self.tickets.push_back((ticket.clone(), Instant::now()));
        while self.tickets.len() > 100 {
            self.tickets.pop_front();
        }
        Some(ticket)
    }
    /// Whether the game itself lists the action, which always wins over the bridge.
    fn lists(&self, id: &str) -> bool {
        self.allowed.contains(id)
    }
    fn admit(
        &mut self,
        session: &str,
        cmd: &Command,
        bridged: bool,
    ) -> Result<Admission, &'static str> {
        if !self.allowed.contains(&cmd.id) && !bridged {
            return Err("Unavailable in this session");
        }
        if !self
            .tickets
            .iter()
            .any(|(t, when)| t == &cmd.ticket && when.elapsed() < Duration::from_millis(1200))
        {
            return Err("Stale or changed cockpit");
        }
        if (DECK["catalog"][&cmd.id]["foot"] == true) != self.foot {
            return Err("Wrong player context");
        }
        let now = Instant::now();
        // A key with a "state" drops its hold while that reading is one of its
        // "tap" values: the helmet key when the helmet is off. A hold is still
        // accepted then, and an unknown reading always needs one.
        let spec = &DECK["catalog"][&cmd.id];
        let free = spec["state"].as_str().is_some_and(|reading| {
            spec["tap"]
                .as_array()
                .is_some_and(|values| values.contains(&self.live[reading]))
        });
        let held = cmd.prepare || cmd.confirm.is_some();
        if spec["guard"] == true && (!free || held) {
            if cmd.prepare {
                let nonce = format!("{:032x}", rand::random::<u128>());
                self.holds
                    .insert(session.to_owned(), (cmd.id.clone(), nonce.clone(), now));
                return Ok(Admission::Prepared(nonce));
            }
            let Some((id, nonce, began)) = self.holds.remove(session) else {
                return Err("Hold required");
            };
            let hold = u128::from(spec["hold"].as_u64().unwrap_or(HOLD_MS));
            if id != cmd.id
                || cmd.confirm.as_ref() != Some(&nonce)
                || !(hold..=6500).contains(&began.elapsed().as_millis())
            {
                return Err("Hold expired or incomplete");
            }
        } else if held {
            return Err("Invalid gesture");
        }
        self.recent
            .retain(|(_, t)| t.elapsed() < Duration::from_secs(3));
        if self.recent.iter().any(|(t, _)| t == &cmd.ticket) {
            return Err("Already sent");
        }
        if self
            .last
            .is_some_and(|t| t.elapsed() < Duration::from_millis(210))
        {
            return Err("Wait before pressing again");
        }
        let Some((channel, token)) = self.connection.clone() else {
            return Err("Disconnected");
        };
        self.recent.push_back((cmd.ticket.clone(), now));
        self.last = Some(now);
        Ok(Admission::Send(channel, token))
    }
}
enum Admission {
    Prepared(String),
    Send(Channel, AsciiMetadataValue),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    id: String,
    ticket: String,
    #[serde(default)]
    prepare: bool,
    confirm: Option<String>,
}
pub async fn command(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(cmd): Json<Command>,
) -> (StatusCode, Json<Value>) {
    if !access.control {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"message":"Control pairing required"})),
        );
    }
    let result = dispatch(&app.feed, &access.session, cmd).await;
    match result {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(msg) => (StatusCode::CONFLICT, Json(json!({"message":msg}))),
    }
}
async fn dispatch(feed: &crate::feed::Feed, session: &str, cmd: Command) -> Result<Value, String> {
    // The SDK stays the first choice. Only an action the game does not list
    // is looked up as a bridge control.
    let listed = feed.gate.lock().unwrap().lists(&cmd.id);
    let press = if listed {
        None
    } else {
        let (bridge, id) = (feed.bridge.clone(), cmd.id.clone());
        tokio::task::spawn_blocking(move || bridge.resolve(&id))
            .await
            .map_err(|_| "Bridge unavailable")?
            .transpose()?
    };
    let admitted = feed
        .gate
        .lock()
        .unwrap()
        .admit(session, &cmd, press.is_some())?;
    let (channel, token) = match admitted {
        Admission::Prepared(nonce) => return Ok(json!({"nonce":nonce})),
        Admission::Send(c, t) => (c, t),
    };
    // After the helmet key goes out, its place is unknown until the log answers.
    let helmet = DECK["catalog"][&cmd.id]["state"] == "helmet";
    if let Some(press) = press {
        let message = feed.bridge.press(&cmd.id, press).await?;
        if helmet {
            feed.helmet.lock().unwrap().pressed(feed.simulated);
        }
        return Ok(json!({"message":message}));
    }
    let mut req = Request::new(TriggerGameActionRequest {
        action_name: cmd.id,
        hold_ms: None,
    });
    req.metadata_mut().insert("authorization", token);
    req.set_timeout(Duration::from_millis(900));
    let mut client = Client::new(channel);
    let reply = tokio::time::timeout(Duration::from_millis(1000), client.trigger_game_action(req))
        .await
        .map_err(|_| "Timeout · result unknown")?
        .map_err(|_| "RPC error · result unknown")?
        .into_inner();
    match reply.status {
        1 => {
            if helmet {
                feed.helmet.lock().unwrap().pressed(feed.simulated);
            }
            Ok(json!({"message":if feed.simulated{"Mock accepted"}else{"Game accepted"}}))
        }
        2 => Err("Unknown action".into()),
        3 => Err("Inactive for this seat or mode".into()),
        4 => Err("Rate limited".into()),
        6 => Err("Hold unavailable".into()),
        7 => Err("Filtered by game".into()),
        _ => Err("Game rejected action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{feed::Feed, frame::demo};
    use sc_telemetry_mock::MockServer;
    #[test]
    fn deck_without_bridge() {
        let mut deck: Value = serde_json::from_str(include_str!("../deck.json")).unwrap();
        without_bridge(&mut deck);
        let catalog = deck["catalog"].as_object().unwrap();
        assert!(catalog.values().all(|spec| spec["bridge"].is_null()));
        // The helmet goes into the hand, which the game lets others ask for.
        assert_eq!(catalog["toggleEquipHelmet"]["state"], "helmet");
        assert!(!deck.to_string().contains("\"toggleAttachHelmet\":{"));
        let foot = deck["pages"]["On foot"].as_array().unwrap();
        assert!(foot.contains(&"toggleEquipHelmet".into()));
        assert!(!foot.contains(&"toggleAttachHelmet".into()));
        assert_eq!(deck["renamed"], json!({"toggleAttachHelmet":"toggleEquipHelmet"}));
    }
    #[tokio::test]
    async fn ground_actions() {
        use sc_telemetry_proto::v1::*;
        let mock = MockServer::builder()
            .frames((1..=200).map(|n| {
                let mut f = demo(n);
                f.vehicle = None;
                f.actor = Some(ActorFrame {
                    state: Some(ActorState {
                        locomotion: ActorLocomotionState::OnFoot as i32,
                        tracked_contract: Some(ActorContract {
                            details: Some(ContractDetails {
                                current_objective: Some(ContractObjective {
                                    text: "Collect parcel".into(),
                                }),
                                ends_at_unix_ms: Some(
                                    f.header.as_ref().unwrap().game_time_unix_ms + 42000,
                                ),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
                f
            }))
            .interval(Duration::from_millis(30))
            .actions([
                ("mobiglas", "player"),
                ("emote_wave", "player_emotes"),
                ("v_lights", "lights_controller"),
            ])
            .passphrase("test")
            .start()
            .await;
        let feed = Feed::new(false);
        let mut rx = feed.display.subscribe();
        let task = tokio::spawn(feed.clone().run(mock.uri(), "test".into()));
        tokio::time::timeout(
            Duration::from_secs(3),
            rx.wait_for(|f| f["ticket"].is_string()),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(rx.borrow()["data"]["objective"], "Collect parcel");
        assert_eq!(rx.borrow()["data"]["remaining"], 42);
        let cmd = |id: &str| Command {
            id: id.into(),
            ticket: rx.borrow()["ticket"].as_str().unwrap().into(),
            prepare: false,
            confirm: None,
        };
        assert!(dispatch(&feed, "a", cmd("v_lights")).await.is_err());
        dispatch(&feed, "a", cmd("mobiglas")).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        dispatch(&feed, "a", cmd("emote_wave")).await.unwrap();
        assert_eq!(mock.counters().trigger_calls, ["mobiglas", "emote_wave"]);
        task.abort();
    }
    #[tokio::test]
    #[cfg_attr(not(feature = "keys"), ignore = "Needs the keyboard bridge")]
    async fn bridge_commands() {
        use crate::{bindings::Book, bridge::Bridge};
        let mock = MockServer::builder()
            .frames((1..=300).map(demo))
            .interval(Duration::from_millis(30))
            .actions([
                ("v_lights", "lights_controller"),
                ("v_engineering_assignment_reset", "spaceship_power"),
            ])
            .passphrase("test")
            .start()
            .await;
        let mut feed = Feed::new(false);
        feed.bridge = Arc::new(Bridge::simulated(Book::files(
            Some("examples/bindings/actionmaps.xml".into()),
            Some("examples/bindings/defaultProfile.xml".into()),
        )));
        let mut rx = feed.display.subscribe();
        let task = tokio::spawn(feed.clone().run(mock.uri(), "test".into()));
        tokio::time::timeout(
            Duration::from_secs(3),
            rx.wait_for(|f| f["ticket"].is_string()),
        )
        .await
        .unwrap()
        .unwrap();
        let cmd = |id: &str| Command {
            id: id.into(),
            ticket: rx.borrow()["ticket"].as_str().unwrap().into(),
            prepare: false,
            confirm: None,
        };
        // One tap, one key: the player's own binding for that action.
        let up = "v_engineering_assignment_weapons_increase";
        let first = cmd(up);
        let again = Command {
            ticket: first.ticket.clone(),
            ..cmd(up)
        };
        let reply = dispatch(&feed, "a", first).await.unwrap();
        assert_eq!(reply["message"], "Simulated key · F5");
        // The same ticket never presses twice, and taps are spaced.
        assert_eq!(dispatch(&feed, "a", again).await.unwrap_err(), "Already sent");
        tokio::time::sleep(Duration::from_millis(300)).await;
        // No keyboard key in the game: nothing is pressed, and the reason is said.
        let unbound = dispatch(&feed, "a", cmd("v_shield_raise_level_back")).await;
        assert!(unbound.unwrap_err().contains("No keyboard key"));
        // An action the game lists goes to the SDK, never to the keyboard.
        dispatch(&feed, "a", cmd("v_engineering_assignment_reset"))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        // A stale ticket is refused for bridge keys as for any other.
        let stale = Command {
            ticket: "0".repeat(32),
            ..cmd("v_shield_raise_level_forward")
        };
        assert!(dispatch(&feed, "a", stale).await.is_err());
        // Guard gestures do not apply to these keys.
        let odd = Command {
            prepare: true,
            ..cmd("v_shield_raise_level_forward")
        };
        assert_eq!(dispatch(&feed, "a", odd).await.unwrap_err(), "Invalid gesture");
        assert_eq!(
            *feed.bridge.sent.lock().unwrap(),
            ["v_engineering_assignment_weapons_increase F5 60"]
        );
        assert_eq!(
            mock.counters().trigger_calls,
            ["v_engineering_assignment_reset"]
        );
        // With the bridge off the same tap is refused.
        feed.gate.lock().unwrap().last = None;
        let mut quiet = feed.clone();
        quiet.bridge = Arc::new(Bridge::off(Book::files(None, None)));
        assert!(dispatch(&quiet, "a", cmd(up)).await.unwrap_err().contains("bridge is off"));
        task.abort();
    }
    #[tokio::test]
    #[cfg_attr(not(feature = "keys"), ignore = "Needs the keyboard bridge")]
    async fn helmet_key() {
        use crate::{bindings::Book, bridge::Bridge};
        use sc_telemetry_proto::v1::*;
        let mock = MockServer::builder()
            .frames((1..=400).map(|n| {
                let mut f = demo(n);
                f.vehicle = None;
                f.actor = Some(ActorFrame {
                    state: Some(ActorState {
                        locomotion: ActorLocomotionState::OnFoot as i32,
                        ..Default::default()
                    }),
                    ..Default::default()
                });
                f
            }))
            .interval(Duration::from_millis(30))
            .actions([("mobiglas", "player")])
            .passphrase("test")
            .start()
            .await;
        let mut feed = Feed::new(false);
        feed.bridge = Arc::new(Bridge::simulated(Book::files(
            None,
            Some("examples/bindings/defaultProfile.xml".into()),
        )));
        let rx = feed.display.subscribe();
        let task = tokio::spawn(feed.clone().run(mock.uri(), "test".into()));
        let id = "toggleAttachHelmet";
        let place = |at| {
            *feed.helmet.lock().unwrap() = crate::drivers::Helmet { at, pressed: None };
            feed.gate.lock().unwrap().last = None;
        };
        let mut seen = rx.clone();
        let mut shown = async |at: Value| {
            tokio::time::timeout(
                Duration::from_secs(3),
                seen.wait_for(|f| f["ticket"].is_string() && f["data"]["helmet"] == at),
            )
            .await
            .unwrap()
            .unwrap();
        };
        let cmd = |prepare, confirm: Option<&str>| Command {
            id: id.into(),
            ticket: rx.borrow()["ticket"].as_str().unwrap().into(),
            prepare,
            confirm: confirm.map(String::from),
        };
        // Until the log says where the helmet is, the key needs its hold.
        shown(Value::Null).await;
        assert_eq!(
            dispatch(&feed, "a", cmd(false, None)).await.unwrap_err(),
            "Hold required"
        );
        // Helmet on: taking it off needs its full second.
        place(Some("worn"));
        shown(json!("worn")).await;
        assert_eq!(
            dispatch(&feed, "a", cmd(false, None)).await.unwrap_err(),
            "Hold required"
        );
        let nonce = dispatch(&feed, "a", cmd(true, None)).await.unwrap()["nonce"]
            .as_str()
            .unwrap()
            .to_owned();
        tokio::time::sleep(Duration::from_millis(700)).await;
        let early = dispatch(&feed, "a", cmd(false, Some(&nonce))).await;
        assert_eq!(early.unwrap_err(), "Hold expired or incomplete");
        let nonce = dispatch(&feed, "a", cmd(true, None)).await.unwrap()["nonce"]
            .as_str()
            .unwrap()
            .to_owned();
        tokio::time::sleep(Duration::from_millis(1100)).await;
        let reply = dispatch(&feed, "a", cmd(false, Some(&nonce)))
            .await
            .unwrap();
        assert_eq!(reply["message"], "Simulated key · Left Alt + H");
        // Right after a press the place is unknown again, so a second tap is refused.
        shown(Value::Null).await;
        feed.gate.lock().unwrap().last = None;
        assert_eq!(
            dispatch(&feed, "a", cmd(false, None)).await.unwrap_err(),
            "Hold required"
        );
        // Helmet on the hip or in the hand: one tap puts it back on.
        for at in ["hip", "hand"] {
            place(Some(at));
            shown(json!(at)).await;
            dispatch(&feed, "a", cmd(false, None)).await.unwrap();
        }
        // A hold is still accepted when a tap would do.
        place(Some("hip"));
        shown(json!("hip")).await;
        assert!(dispatch(&feed, "a", cmd(true, None)).await.unwrap()["nonce"].is_string());
        assert_eq!(
            *feed.bridge.sent.lock().unwrap(),
            [
                "toggleAttachHelmet Left Alt + H 60",
                "toggleAttachHelmet Left Alt + H 60",
                "toggleAttachHelmet Left Alt + H 60"
            ]
        );
        // Nothing went to the game's own action service.
        assert!(mock.counters().trigger_calls.is_empty());
        task.abort();
    }
    #[tokio::test]
    #[cfg_attr(not(feature = "keys"), ignore = "Needs the keyboard bridge")]
    async fn bridge_keys_stay_in_the_seat() {
        use crate::{bindings::Book, bridge::Bridge};
        use sc_telemetry_proto::v1::*;
        let mock = MockServer::builder()
            .frames((1..=200).map(|n| {
                let mut f = demo(n);
                f.vehicle = None;
                f.actor = Some(ActorFrame {
                    state: Some(ActorState {
                        locomotion: ActorLocomotionState::OnFoot as i32,
                        ..Default::default()
                    }),
                    ..Default::default()
                });
                f
            }))
            .interval(Duration::from_millis(30))
            .passphrase("test")
            .start()
            .await;
        let mut feed = Feed::new(false);
        feed.bridge = Arc::new(Bridge::simulated(Book::files(None, None)));
        let mut rx = feed.display.subscribe();
        let task = tokio::spawn(feed.clone().run(mock.uri(), "test".into()));
        // The game lists nothing here, and the bridge alone keeps keys live.
        tokio::time::timeout(
            Duration::from_secs(3),
            rx.wait_for(|f| f["ticket"].is_string()),
        )
        .await
        .unwrap()
        .unwrap();
        let cmd = Command {
            id: "v_engineering_assignment_reset".into(),
            ticket: rx.borrow()["ticket"].as_str().unwrap().into(),
            prepare: false,
            confirm: None,
        };
        assert_eq!(dispatch(&feed, "a", cmd).await.unwrap_err(), "Wrong player context");
        assert!(feed.bridge.sent.lock().unwrap().is_empty());
        task.abort();
    }
    #[tokio::test]
    async fn player_commands() {
        let mock = MockServer::builder()
            .frames((1..=300).map(demo))
            .interval(Duration::from_millis(30))
            .actions([
                ("v_lights", "lights_controller"),
                ("v_power_set_off", "spaceship_power"),
                ("bogus", "test"),
            ])
            .passphrase("test")
            .start()
            .await;
        let feed = Feed::new(false);
        let mut rx = feed.display.subscribe();
        let task = tokio::spawn(feed.clone().run(mock.uri(), "test".into()));
        tokio::time::timeout(
            Duration::from_secs(3),
            rx.wait_for(|f| f["ticket"].is_string()),
        )
        .await
        .unwrap()
        .unwrap();
        let make = |id: &str| Command {
            id: id.into(),
            ticket: rx.borrow()["ticket"].as_str().unwrap().into(),
            confirm: None,
            prepare: false,
        };
        assert!(mock.counters().trigger_calls.is_empty());
        for id in ["bogus", "v_vtol_toggle", "v_power_set_off"] {
            assert!(dispatch(&feed, "a", make(id)).await.is_err())
        }
        let cmd = make("v_lights");
        let replay = Command { ..make("v_lights") };
        dispatch(&feed, "a", cmd).await.unwrap();
        assert!(dispatch(&feed, "a", replay).await.is_err());
        let hold = || Command {
            prepare: true,
            ..make("v_power_set_off")
        };
        let nonce = dispatch(&feed, "a", hold()).await.unwrap()["nonce"]
            .as_str()
            .unwrap()
            .to_owned();
        let release = || Command {
            confirm: Some(nonce.clone()),
            ..make("v_power_set_off")
        };
        assert!(dispatch(&feed, "b", release()).await.is_err());
        assert!(dispatch(&feed, "a", release()).await.is_err());
        let ok = dispatch(&feed, "a", hold()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(2050)).await;
        let finish = || Command {
            confirm: Some(ok["nonce"].as_str().unwrap().into()),
            ..make("v_power_set_off")
        };
        dispatch(&feed, "a", finish()).await.unwrap();
        assert!(dispatch(&feed, "a", finish()).await.is_err());
        assert_eq!(
            mock.counters().trigger_calls,
            ["v_lights", "v_power_set_off"]
        );
        task.abort();
    }
}
