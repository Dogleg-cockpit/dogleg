use sc_telemetry_proto::v1::*;
use serde_json::{Value, json};

#[derive(Default)]
pub struct Sequence {
    pub last: Option<u64>,
    pub gaps: u64,
    pub duplicates: u64,
}
impl Sequence {
    pub fn observe(&mut self, n: u64) -> bool {
        if let Some(prev) = self.last {
            if prev == n {
                self.duplicates += 1;
                return false;
            }
            self.gaps += n.saturating_sub(prev).saturating_sub(1);
        }
        self.last = Some(n);
        true
    }
}

/// The game reports the hydrogen tank as exactly empty while the engines are
/// off, and as full again once they run. Recordings from 22 Dec 2026 show the
/// reading snap from above 90% to 0.000 between two samples 15 times in 30
/// segments, and never pass below 5% on the way. A tank that runs dry does.
/// Such a zero is no reading, so it becomes absent, with the reason in `quiet`.
#[derive(Default)]
pub struct Fuel {
    ship: Value,
    last: Option<f64>,
    zero: bool,
    off: bool,
}
impl Fuel {
    pub fn apply(&mut self, d: &mut Value) {
        if d["ship"] != self.ship {
            *self = Self {
                ship: d["ship"].clone(),
                ..Default::default()
            };
        }
        let Some(level) = d["h2"].as_f64() else {
            self.zero = false;
            return;
        };
        if level > 0. {
            (self.last, self.zero, self.off) = (Some(level), false, false);
            return;
        }
        // Judge the zero once, as it arrives. A tank that was nearly empty
        // with the engines running keeps its zero and its alert.
        if !self.zero {
            self.zero = true;
            self.off = self.last.is_some_and(|before| before > 0.05) || d["engines"] == false;
        }
        if self.off {
            let reason = if d["engines"] == false {
                "engines off"
            } else {
                "no reading"
            };
            d["h2"] = Value::Null;
            if let Some(quiet) = d["quiet"].as_object_mut() {
                quiet.insert("h2".into(), json!(reason));
            }
        }
    }
}
pub fn view(f: &TelemetryStreamResponse) -> Value {
    let v = f.vehicle.as_ref().and_then(|x| x.state.as_ref());
    let flight = v.and_then(|x| x.flight.as_ref());
    let i = flight.and_then(|x| x.instruments.as_ref());
    let s = flight.and_then(|x| x.state.as_ref());
    let settings = flight.and_then(|x| x.settings.as_ref());
    let shields = v.and_then(|x| x.shields.as_ref());
    let q = v.and_then(|x| x.quantum_travel.as_ref());
    let a = f.actor.as_ref().and_then(|x| x.state.as_ref());
    let environment = f.actor.as_ref().and_then(|x| x.environment.as_ref());
    let place = a.and_then(|x| x.location.as_ref());
    let vitals = f.actor.as_ref().and_then(|x| x.vitals.as_ref());
    let fraction = |g: Option<&Gauge>| g.filter(|x| x.max > 0.).map(|x| x.current / x.max);
    let contract = a.and_then(|x| x.tracked_contract.as_ref()?.details.as_ref());
    let remaining = contract.and_then(|c| {
        let now = f.header.as_ref()?.game_time_unix_ms;
        let end = c.ends_at_unix_ms?;
        (now > 0 && end > 0).then(|| end.saturating_sub(now).max(0) / 1000)
    });
    let d = f.game.as_ref().and_then(|x| x.debug.as_ref());
    let w = f.weapons.as_ref();
    let pilot_names = w
        .filter(|_| {
            a.is_some_and(|actor| actor.crew_role == 1)
                && v.is_some_and(|ship| matches!(ship.r#type, 1..=3))
        })
        .map(|frame| {
            frame
                .weapons
                .iter()
                .map(|gun| gun.name.trim())
                .filter(|n| !n.is_empty() && n.len() <= 192 && !n.chars().any(char::is_control))
                .take(64)
                .collect::<Vec<_>>()
        })
        .filter(|names| !names.is_empty());
    let panel = v.and_then(|x| x.annunciators.as_ref());
    let quiet = v.map(|x| {
        let mut out = expected(
            x.master_mode.as_ref().map(|m| m.mode),
            a.and_then(|actor| actor.operator_mode),
            q.map(|drive| drive.state),
        );
        // LIVE trace, 21 Dec 2026: in SCM the shield light rests at "minor"
        // with full shields, on a fresh ship too. Only "major" is a fault.
        if panel.is_some_and(|p| matches!(p.shld, 3 | 4)) {
            out.as_object_mut()
                .unwrap()
                .entry("shields")
                .or_insert_with(|| json!("resting light"));
        }
        out
    });
    let weapon_issue = w
        .filter(|_| panel.is_some_and(|p| matches!(p.wpn, 3..=6)))
        .and_then(|frame| {
            weapon_issue(
                v.and_then(|x| x.power.as_ref()).map(|p| p.weapons),
                &frame.weapons,
            )
        });
    let count = |kind| {
        w?.countermeasures
            .iter()
            .find(|c| c.r#type == kind)
            .map(|c| c.amount)
    };
    let out = json!({
    "quiet":quiet,"weaponIssue":weapon_issue,
    "warnings":panel.map(|a|json!({"missile":a.misl,"hit":a.hit,"proximity":a.prox,"power":a.pwr,"thrusters":a.thr,"cooling":a.cool,"shields":a.shld,"weapons":a.wpn,"radar":a.radr,"drive":a.qdrv})),
    "boostCritical":i.and_then(|x|x.boost.as_ref()).map(|x|x.critical),
    "operator":a.and_then(|x|x.operator_mode),"role":a.map(|x|x.crew_role),
    "engines":v.and_then(|x|x.power.as_ref()).map(|x|x.engines),"shieldPower":v.and_then(|x|x.power.as_ref()).map(|x|x.shield_generators),"weaponsPower":v.and_then(|x|x.power.as_ref()).map(|x|x.weapons),
    "esp":settings.and_then(|x|x.ifcs_esp.as_ref()).map(|x|x.active),
    "limiter":settings.and_then(|x|x.ifcs_speed_limiter.as_ref()).map(|x|x.active),
    "doors":v.and_then(|x|x.doors.as_ref()).map(|x|x.open_state),"locks":v.and_then(|x|x.doors.as_ref()).map(|x|x.lock_state),
    "vehicleClass":v.map(|x|&x.class_name),"vehicleType":v.map(|x|x.r#type),
    "radar":i.map(|x|x.radar_altitude),"distance":q.and_then(|x|x.remaining_distance_m),
    "cooling":v.and_then(|x|x.power.as_ref()).map(|x|x.coolers),
    "ship":v.map(|x|if x.name.is_empty(){&x.class_name}else{&x.name}),"maker":v.map(|x|&x.manufacturer),
    "mode":v.and_then(|x|x.master_mode.as_ref()).map(|x|x.mode),
    "health":v.and_then(|x|x.health),"shield":shields.map(|x|x.level),"faces":shields.map(|x|&x.faces),
    "speed":i.map(|x|x.speed),"heading":i.map(|x|x.heading),"altitude":i.and_then(|x|x.altitude),
    "climb":i.map(|x|x.vertical_speed_indicator),"g":i.and_then(|x|x.g_meter.as_ref()).map(|x|x.current),
    "h2":i.map(|x|x.hydrogen_fuel),"qt":i.and_then(|x|x.quantum_fuel),"boost":i.and_then(|x|x.boost.as_ref()).map(|x|x.reserves),
    "gear":s.and_then(|x|x.gear),"vtol":s.and_then(|x|x.vtol),"landed":s.map(|x|x.is_landed),
    "lowLight":f.turret.as_ref().map(|t|t.light_amplification).or_else(||settings.map(|x|x.flight_light_amplification)),
    "lights":v.map(|x|x.lights_enabled),"coupled":settings.and_then(|x|x.ifcs_coupled.as_ref()).map(|x|x.active),
    "safe":settings.and_then(|x|x.ifcs_g_safe.as_ref()).map(|x|x.active),
    "dest":q.and_then(|x|x.destination.as_ref()).map(|x|&x.display_name),"eta":q.and_then(|x|x.eta_seconds),
    "location":a.and_then(|x|x.location.as_ref()).map(|l|l.hierarchy.iter().map(|x|x.display_name.as_str()).collect::<Vec<_>>().join(" / ")),
    "movement":a.and_then(|x|match x.locomotion(){ActorLocomotionState::OnFoot=>Some("On foot"),ActorLocomotionState::Eva=>Some("EVA"),ActorLocomotionState::Seated=>Some("Seated"),_=>None}),
    "jumpState":q.map(|x|x.state),
    "spool":q.map(|x|x.spool_ratio),"calibration":q.map(|x|x.calibration_ratio),
    // Shown in the header on the owner's request. The game sends 0 before it knows the figure.
    "balance":a.map(|x|x.uec_balance).filter(|x|*x>0),
    "pulse":vitals.map(|v|v.heart_rate),"ambient":environment.map(|e|e.external_temperature),"breathable":environment.map(|e|e.breathable_atmosphere),
    "nutrition":fraction(vitals.and_then(|v|v.hunger.as_ref())),"hydration":fraction(vitals.and_then(|v|v.thirst.as_ref())),
    "vitalHealth":fraction(vitals.and_then(|x|x.health.as_ref())),
    "oxygen":fraction(vitals.and_then(|x|x.oxygen.as_ref())),
    "mission":contract.map(|x|&x.title),"giver":contract.map(|x|&x.giver_name),
    "objective":contract.and_then(|x|x.current_objective.as_ref()).map(|x|&x.text),
    "progress":contract.filter(|c|c.objectives_total>0).map(|c|format!("{} / {}",c.objectives_completed,c.objectives_total)),
    "remaining":remaining,
    "pilotWeapons":pilot_names,
    "guns":w.map(|frame|frame.weapons.iter().take(64).map(|g|json!({"name":g.name,"powered":g.is_powered,"ready":g.ready_to_fire,"preset":g.contained_in_preset})).collect::<Vec<_>>()),
    "ready":w.filter(|x|!x.weapons.is_empty()).map(|x|format!("{}/{}",x.weapons.iter().filter(|y|y.ready_to_fire).count(),x.weapons.len())),
    "decoy":count(1),"noise":count(2),
    "fps":d.map(|x|x.fps),"server":d.and_then(|x|x.server.as_ref()).map(|x|x.fps),
    "ping":d.and_then(|x|x.network.as_ref()).map(|x|x.ping_ms),"shard":d.and_then(|x|x.shard_id.as_ref()),
    "shardName":d.and_then(|x|x.shard_name.as_ref()).filter(|x|!x.trim().is_empty()),
    // The pilot's surroundings, for the on-foot Environment panel.
    "gravity":vitals.map(|v|v.gravity),"pressure":vitals.map(|v|v.pressure),
    "bodyTemp":vitals.and_then(|v|v.body_temperature.as_ref()).map(|g|g.current),
    "intoxication":vitals.map(|v|v.intoxication_level),
    "radiation":environment.map(|e|e.ambient_radiation_rate),
    "jurisdiction":place.and_then(|l|l.jurisdiction.as_ref()).map(|x|&x.display_name),
    "armistice":place.map(|l|l.armistice_zone),"crimeStat":a.map(|x|x.crime_stat)
    });
    // Settings and states the key labels and the reactive displays read.
    // Kept apart from the block above, which is at the macro's size limit.
    let power = v.and_then(|x| x.power.as_ref());
    let sights = w.and_then(|x| x.settings.as_ref());
    let boost = i.and_then(|x| x.boost.as_ref());
    let shake = f.force_feedback.as_ref();
    let nav = v.and_then(|x| x.master_mode.as_ref()).map(|m| m.mode) == Some(1);
    let more = json!({
    "gimbalsLocked":sights.map(|x|x.gimbals_locked),"lagPips":sights.map(|x|x.use_lag_pips),
    "precisionLines":sights.map(|x|x.precision_lines),"fadingPips":sights.map(|x|x.use_fading_pips),
    "staggered":sights.map(|x|x.staggered_fire),
    "preset":w.map(|x|x.preset_name.trim()).filter(|x|!x.is_empty()&&x.len()<=64&&!x.chars().any(char::is_control)),
    "advancedHud":settings.map(|x|if nav{x.advanced_hud_enabled_nav}else{x.advanced_hud_enabled_scm}),
    "cruise":settings.and_then(|x|x.ifcs_cruise_mode.as_ref()).map(|x|x.active),
    "proximityAssist":settings.and_then(|x|x.ifcs_proximity_assist.as_ref()).map(|x|x.active),
    "powerplants":power.map(|x|x.powerplants),"lifeSupport":power.map(|x|x.life_support),
    "sensors":power.map(|x|x.sensors),
    "boosting":boost.map(|x|x.engaged),"gMax":i.and_then(|x|x.g_meter.as_ref()).map(|x|x.max).filter(|x|*x>0.),
    "density":i.map(|x|x.atmospheric_density),
    "spooled":v.and_then(|x|x.master_mode.as_ref()).map(|x|x.spooled),
    "transform":s.and_then(|x|x.transformation),
    // Force feedback levels, 0 to 1. Only the displays use them.
    "gunfire":shake.map(|x|x.gunfire),"shaker":shake.map(|x|x.stick_shaker),
    "frameMs":d.map(|x|x.frame_time_ms).filter(|x|*x>0.),"gpuMs":d.and_then(|x|x.gpu_ms),
    // Which contract in the game files this is.
    "contractId":contract.map(|x|x.contract_id.as_str()).filter(|x|x.len()==36),
    "cpuMs":d.map(|x|x.main_thread_ms.max(x.render_thread_ms)).filter(|x|*x>0.),
    "vram":d.and_then(|x|x.vram.as_ref()).filter(|x|x.budget_mb>0).map(|x|x.used_mb as f32/x.budget_mb as f32),
    "loss":d.and_then(|x|x.network.as_ref()).map(|x|x.packet_loss_percent),
    "hitches":d.and_then(|x|x.server.as_ref()).map(|x|x.hitch_count)
    });
    let mut out = out;
    if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
        out.extend(more);
    }
    out
}

/// Warnings the current flight mode explains, as alert rule and reason.
/// The dashboards leave these out. Hull, hit, missile, power and cooling
/// warnings are never quieted.
///
/// - `shield`: the shield level alerts. `shields`: the shield system light.
/// - NAV master mode drops shields and takes weapons offline.
/// - Quantum travel also sets the thruster light.
/// - Scan, mining, salvage, refuel and quantum operator modes put the guns away.
fn expected(mode: Option<i32>, operator: Option<i32>, jump: Option<i32>) -> Value {
    let mut out = serde_json::Map::new();
    let mut add = |keys: &[&str], why: &str| {
        for k in keys {
            out.entry(*k).or_insert_with(|| json!(why));
        }
    };
    if jump == Some(QuantumTravelState::Traveling as i32) {
        add(
            &["shield", "shields", "weapons", "thrusters"],
            "quantum travel",
        );
    }
    // The thruster light flashes again while the drive cools after arrival.
    if jump == Some(QuantumTravelState::Cooldown as i32) {
        add(&["thrusters"], "quantum exit");
    }
    if jump == Some(QuantumTravelState::Aligning as i32) {
        add(&["weapons"], "quantum spool");
    }
    if mode == Some(VehicleMasterMode::Navigation as i32) {
        add(&["shield", "shields", "weapons"], "NAV mode");
    }
    let seat = match operator {
        Some(6) => "scan mode",
        Some(7) => "mining mode",
        Some(8) => "quantum mode",
        Some(9) => "refuel mode",
        Some(11) => "salvage mode",
        _ => "",
    };
    if !seat.is_empty() {
        add(&["weapons"], seat);
    }
    Value::Object(out)
}
/// What the weapon readings say about an active weapon warning. The game
/// reports no power levels, only whether each gun has power and can fire.
fn weapon_issue(power: Option<bool>, guns: &[WeaponState]) -> Option<Value> {
    let total = guns.len();
    let dark = guns.iter().filter(|g| !g.is_powered).count();
    let waiting = guns
        .iter()
        .filter(|g| g.is_powered && !g.ready_to_fire)
        .count();
    let (text, short) = if power == Some(false) {
        ("Weapon power is off".to_owned(), "POWER OFF".to_owned())
    } else if dark > 0 {
        (
            format!(
                "{dark} of {total} guns {} no power",
                if dark == 1 { "has" } else { "have" }
            ),
            format!("{dark}/{total} NO POWER"),
        )
    } else if waiting > 0 {
        (
            format!("{waiting} of {total} guns not ready to fire"),
            format!("{waiting}/{total} NOT READY"),
        )
    } else {
        return None;
    };
    Some(json!({"text":text,"short":short}))
}

pub fn demo(n: u64) -> TelemetryStreamResponse {
    let t = n as f32 * std::f32::consts::TAU / 1200.;
    let instruments = VehicleFlightInstruments {
        speed: 286. + 42. * t.sin(),
        radar_altitude: 120. + 40. * t.sin(),
        heading: 124. + 18. * t.sin(),
        altitude: Some(4280. + 140. * t.sin()),
        vertical_speed_indicator: 14.66 * t.cos(),
        hydrogen_fuel: 0.78,
        quantum_fuel: Some(0.92),
        boost: Some(VehicleThrusterBoost {
            reserves: 0.76 + 0.10 * t.cos(),
            ..Default::default()
        }),
        g_meter: Some(Gauge {
            current: 1.4 + 0.6 * t.sin(),
            max: 3.,
        }),
        ..Default::default()
    };
    let on = Some(Availability {
        active: true,
        enabled: true,
    });
    let flight = VehicleFlight {
        instruments: Some(instruments),
        state: Some(VehicleFlightState {
            gear: Some(1),
            vtol: Some(1),
            ..Default::default()
        }),
        settings: Some(VehicleFlightSettings {
            ifcs_coupled: on,
            ifcs_g_safe: on,
            ..Default::default()
        }),
    };
    let ship = VehicleState {
        name: "Aurora Mk II".into(),
        class_name: "RSI_Aurora_Mk2".into(),
        r#type: 1,
        manufacturer: "Roberts Space Industries".into(),
        flight: Some(flight),
        health: Some(0.97),
        power: Some(VehiclePowerState {
            powerplants: true,
            engines: true,
            weapons: true,
            coolers: true,
            life_support: true,
            gravity_generators: true,
            sensors: true,
            shield_generators: true,
            shield_emitters: true,
        }),
        shields: Some(VehicleShields {
            level: 0.88,
            faces: vec![0.96, 0.82, 0.74, 1.],
        }),
        master_mode: Some(VehicleMasterModeState {
            mode: 2,
            spooled: true,
        }),
        quantum_travel: Some(VehicleQuantumTravel {
            destination: Some(LocationName {
                display_name: "Port Tressler".into(),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    TelemetryStreamResponse {
        header: Some(FrameHeader {
            sequence: n,
            game_time_unix_ms: 1700000000000 + n as i64 * 50,
        }),
        game: Some(GameFrame {
            state: 3,
            debug: Some(GameDebugInfo {
                fps: 83. + 5. * t.cos(),
                server: Some(ServerPerformance {
                    fps: 29.8,
                    ..Default::default()
                }),
                network: Some(NetworkStats {
                    ping_ms: 36.,
                    ..Default::default()
                }),
                shard_id: Some("SIM-EU-042".into()),
                ..Default::default()
            }),
            ..Default::default()
        }),
        vehicle: Some(VehicleFrame { state: Some(ship) }),
        actor: Some(ActorFrame {
            state: Some(ActorState {
                operator_mode: Some(2),
                crew_role: 1,
                location: Some(ActorLocation {
                    hierarchy: ["Stanton", "microTech"]
                        .map(|x| LocationName {
                            display_name: x.into(),
                            ..Default::default()
                        })
                        .into(),
                    ..Default::default()
                }),
                tracked_contract: Some(ActorContract {
                    details: Some(ContractDetails {
                        title: "Deliver supplies to Port Tressler".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        weapons: Some(WeaponsFrame {
            weapons: vec![
                WeaponState {
                    name: "Demo laser repeater".into(),
                    is_powered: true,
                    contained_in_preset: true,
                    ready_to_fire: true,
                    ..Default::default()
                };
                4
            ],
            countermeasures: vec![
                Countermeasures {
                    r#type: 1,
                    amount: 42,
                },
                Countermeasures {
                    r#type: 2,
                    amount: 5,
                },
            ],
            settings: Some(WeaponsSettings {
                precision_lines: true,
                use_fading_pips: true,
                ..Default::default()
            }),
            preset_name: "Lasers".into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}
#[test]
fn presence_and_sequence() {
    let f = view(&Default::default());
    assert!(f["speed"].is_null() && f["faces"].is_null());
    let mut seq = Sequence::default();
    for n in [10, 11, 11, 14, 1] {
        seq.observe(n);
    }
    assert_eq!((seq.gaps, seq.duplicates), (2, 1));
    assert!(f["lowLight"].is_null());
    let mut ship = demo(1);
    ship.vehicle
        .as_mut()
        .unwrap()
        .state
        .as_mut()
        .unwrap()
        .flight
        .as_mut()
        .unwrap()
        .settings
        .as_mut()
        .unwrap()
        .flight_light_amplification = true;
    assert_eq!(view(&ship)["lowLight"], true);
    ship.vehicle
        .as_mut()
        .unwrap()
        .state
        .as_mut()
        .unwrap()
        .annunciators = Some(VehicleAnnunciator {
        misl: 5,
        hit: 3,
        ..Default::default()
    });
    assert_eq!(view(&ship)["warnings"]["missile"], 5);
    assert_eq!(view(&ship)["warnings"]["hit"], 3);
    ship.turret = Some(TurretFrame {
        light_amplification: false,
    });
    assert_eq!(view(&ship)["lowLight"], false);
    ship.vehicle
        .as_mut()
        .unwrap()
        .state
        .as_mut()
        .unwrap()
        .health = Some(0.);
    assert_eq!(view(&ship)["health"], 0.);
    assert_eq!(view(&ship)["guns"][0]["powered"], true);
}
#[test]
fn flight_mode_explains_warnings() {
    // SCM flight: nothing is expected, so every warning shows.
    assert_eq!(expected(Some(2), Some(2), Some(2)), json!({}));
    assert_eq!(expected(None, None, None), json!({}));
    let travel = expected(Some(1), Some(8), Some(4));
    for k in ["shield", "shields", "weapons", "thrusters"] {
        assert_eq!(travel[k], "quantum travel", "{k}");
    }
    let nav = expected(Some(1), Some(2), Some(2));
    assert_eq!(nav["shield"], "NAV mode");
    assert_eq!(nav["weapons"], "NAV mode");
    assert!(nav["thrusters"].is_null());
    let scan = expected(Some(2), Some(6), Some(2));
    assert_eq!(scan, json!({"weapons":"scan mode"}));
    assert!(expected(Some(2), Some(7), None)["shield"].is_null());

    let gun = |is_powered, ready_to_fire| WeaponState {
        is_powered,
        ready_to_fire,
        ..Default::default()
    };
    let guns = [gun(true, true), gun(false, false), gun(false, false)];
    assert_eq!(
        weapon_issue(Some(true), &guns).unwrap()["text"],
        "2 of 3 guns have no power"
    );
    assert_eq!(
        weapon_issue(Some(false), &guns).unwrap()["short"],
        "POWER OFF"
    );
    assert_eq!(
        weapon_issue(None, &[gun(true, false), gun(true, true)]).unwrap()["short"],
        "1/2 NOT READY"
    );
    assert!(weapon_issue(Some(true), &[gun(true, true)]).is_none());

    // The detail rides only on an active weapon warning.
    let mut ship = demo(1);
    assert!(view(&ship)["weaponIssue"].is_null());
    assert_eq!(view(&ship)["quiet"], json!({}));
    ship.weapons.as_mut().unwrap().weapons[0].is_powered = false;
    let state = ship.vehicle.as_mut().unwrap().state.as_mut().unwrap();
    state.annunciators = Some(VehicleAnnunciator {
        wpn: 4,
        thr: 3,
        ..Default::default()
    });
    assert_eq!(view(&ship)["weaponIssue"]["short"], "1/4 NO POWER");
    // The shield light rests at minor in SCM. Only a major state is a fault.
    let state = ship.vehicle.as_mut().unwrap().state.as_mut().unwrap();
    state.annunciators.as_mut().unwrap().shld = 4;
    assert_eq!(view(&ship)["quiet"], json!({"shields":"resting light"}));
    let state = ship.vehicle.as_mut().unwrap().state.as_mut().unwrap();
    state.annunciators.as_mut().unwrap().shld = 6;
    assert_eq!(view(&ship)["quiet"], json!({}));
    assert_eq!(
        expected(Some(1), Some(8), Some(5))["thrusters"],
        "quantum exit"
    );
    let state = ship.vehicle.as_mut().unwrap().state.as_mut().unwrap();
    state.master_mode.as_mut().unwrap().mode = 1;
    state.quantum_travel.as_mut().unwrap().state = 4;
    let data = view(&ship);
    assert_eq!(data["quiet"]["thrusters"], "quantum travel");
    assert_eq!(data["warnings"]["thrusters"], 3);
    assert!(view(&Default::default())["quiet"].is_null());
    // Quantum progress and the balance pass through. A zero balance is "not known yet".
    let state = ship.vehicle.as_mut().unwrap().state.as_mut().unwrap();
    state.quantum_travel.as_mut().unwrap().spool_ratio = 0.5;
    assert!(data["balance"].is_null());
    let actor = ship.actor.as_mut().unwrap().state.as_mut().unwrap();
    actor.uec_balance = 1_234_567;
    let data = view(&ship);
    assert_eq!(data["balance"], 1_234_567);
    assert_eq!(data["spool"], 0.5);
    assert_eq!(data["dest"], "Port Tressler");
    // The surroundings come with the actor frame and are absent without one.
    assert_eq!(data["armistice"], false);
    assert_eq!(data["crimeStat"], 0);
    assert!(data["jurisdiction"].is_null() && data["shardName"].is_null());
    assert!(view(&Default::default())["armistice"].is_null());
    // Weapon settings and power states label the keys. Absent frames stay null.
    assert_eq!(data["precisionLines"], true);
    assert_eq!(data["gimbalsLocked"], false);
    assert_eq!(data["preset"], "Lasers");
    assert_eq!(data["advancedHud"], false);
    assert!(data["shieldPower"] == true && data["gunfire"].is_null());
    assert!(view(&Default::default())["powerplants"].is_null());
    assert!(view(&Default::default())["staggered"].is_null());
    let state = ship.vehicle.as_mut().unwrap().state.as_mut().unwrap();
    state.power = Some(VehiclePowerState {
        engines: true,
        ..Default::default()
    });
    let settings = state.flight.as_mut().unwrap().settings.as_mut().unwrap();
    settings.advanced_hud_enabled_nav = true;
    ship.force_feedback = Some(ForceFeedbackFrame {
        gunfire: 0.5,
        ..Default::default()
    });
    let data = view(&ship);
    // The ship is in NAV here, so the NAV setting is the one that counts.
    assert_eq!(data["advancedHud"], true);
    assert_eq!(data["engines"], true);
    assert_eq!(data["weaponsPower"], false);
    assert_eq!(data["gunfire"], 0.5);
}
#[test]
fn hydrogen_reads_empty_with_engines_off() {
    let frame = |level: f64, engines: bool| json!({"ship":"Prowler","h2":level,"engines":engines,"quiet":{}});
    let mut fuel = Fuel::default();
    // A snap from a healthy tank to zero is no reading, whatever the engines say.
    let mut d = frame(0.93, true);
    fuel.apply(&mut d);
    assert_eq!(d["h2"], 0.93);
    let mut d = frame(0., true);
    fuel.apply(&mut d);
    assert!(d["h2"].is_null());
    assert_eq!(d["quiet"]["h2"], "no reading");
    let mut d = frame(0., false);
    fuel.apply(&mut d);
    assert!(d["h2"].is_null());
    assert_eq!(d["quiet"]["h2"], "engines off");
    // The reading returns with the engines.
    let mut d = frame(0.93, true);
    fuel.apply(&mut d);
    assert_eq!((&d["h2"], &d["quiet"]), (&json!(0.93), &json!({})));
    // A tank that runs dry in flight keeps its zero, also once the engines stop.
    for level in [0.04, 0.01, 0.] {
        d = frame(level, true);
        fuel.apply(&mut d);
    }
    assert_eq!(d["h2"], 0.);
    let mut d = frame(0., false);
    fuel.apply(&mut d);
    assert_eq!(d["h2"], 0.);
    // Joining a ship that is already off: the first zero is no reading.
    let mut d = json!({"ship":"Pulse","h2":0.0,"engines":false,"quiet":{}});
    fuel.apply(&mut d);
    assert!(d["h2"].is_null());
    // A different ship starts fresh, and one with engines on and no fuel alerts.
    let mut d = json!({"ship":"Titan","h2":0.0,"engines":true,"quiet":{}});
    fuel.apply(&mut d);
    assert_eq!(d["h2"], 0.);
}
