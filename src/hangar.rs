//! A model catalogue, not a record of visits. No owner or pilot identity is inferred.
use crate::flight_totals::Totals;
use crate::{App, control::Access, devices::protect};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use crate::keep::Mutex;
use std::{
    fs,
    sync::Arc,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weapons {
    pub names: Vec<String>,
    pub at: i64,
    pub token: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Service {
    date: String,
    note: String,
    cost: String,
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Details {
    source: String,
    price: String,
    currency: String,
    acquired: String,
    insurance: String,
    location: String,
    loadout: String,
    weapons: Option<Weapons>,
    maintenance: Vec<Service>,
    automatic: bool,
    totals: Totals,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Credit {
    #[serde(default)]
    corrected: bool,
    id: i64,
    token: String,
    ship: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ship {
    id: String,
    model: String,
    class: String,
    #[serde(default, rename = "vehicleType")]
    vehicle_type: u8,
    maker: String,
    label: String,
    kind: String,
    expires: String,
    #[serde(default)]
    details: Details,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    revision: u64,
    discover: bool,
    ships: Vec<Ship>,
    #[serde(default)]
    filed: Vec<Credit>,
}
pub struct Hangar {
    path: String,
    data: Mutex<Option<Book>>,
}
fn valid(b: &Book) -> bool {
    b.ships.len() <= 500
        && b.filed.len() <= 200
        && b.filed.iter().enumerate().all(|(i, c)| {
            c.id > 0
                && c.token.len() == 32
                && c.token.bytes().all(|b| b.is_ascii_hexdigit())
                && b.ships.iter().any(|s| s.id == c.ship)
                && !b.filed[..i].iter().any(|x| x.token == c.token)
        })
        && b.ships.iter().enumerate().all(|(i, s)| {
            let d = &s.details;
            let money = |v: &str| {
                v.is_empty()
                    || v.len() <= 18 && v.parse::<f64>().is_ok_and(|x| (0.0..=1e15).contains(&x))
            };
            matches!(d.source.as_str(), "" | "Pledge" | "In-game")
                && (d.source.is_empty() || s.kind == "Owned")
                && d.totals.valid()
                && money(&d.price)
                && d.currency.len() <= 10
                && d.acquired.len() <= 10
                && d.insurance.len() <= 160
                && d.location.len() <= 160
                && d.loadout.len() <= 4000
                && d.weapons.as_ref().is_none_or(|w| {
                    w.at > 0
                        && w.token.len() <= 32
                        && !w.names.is_empty()
                        && w.names.len() <= 64
                        && w.names.iter().all(|n| {
                            !n.trim().is_empty()
                                && n.len() <= 192
                                && !n.chars().any(char::is_control)
                        })
                })
                && d.maintenance.len() <= 100
                && d.maintenance.iter().all(|m| {
                    m.date.len() <= 10
                        && !m.note.trim().is_empty()
                        && m.note.len() <= 1000
                        && money(&m.cost)
                })
                && !s.id.is_empty()
                && !s.model.trim().is_empty()
                && !b.ships[..i].iter().any(|x| x.id == s.id)
                && [&s.id, &s.model, &s.class, &s.maker, &s.label]
                    .iter()
                    .all(|f| f.len() <= 256 && !f.chars().any(char::is_control))
                && matches!(
                    s.kind.as_str(),
                    "Unclassified" | "Owned" | "Rented" | "Not mine"
                )
                && (s.expires.is_empty()
                    || (s.kind == "Rented"
                        && s.expires.len() == 10
                        && s.expires.bytes().enumerate().all(|(i, c)| {
                            if i == 4 || i == 7 {
                                c == b'-'
                            } else {
                                c.is_ascii_digit()
                            }
                        })))
        })
}
impl Book {
    fn discover(&mut self, d: &Value) -> bool {
        let model = d["ship"].as_str().unwrap_or("").trim();
        let class = d["vehicleClass"].as_str().unwrap_or("");
        if !self.discover
            || model.is_empty()
            || !at_controls(d)
            || self.ships.iter().any(|s| {
                if !class.is_empty() && !s.class.is_empty() {
                    s.class == class
                } else {
                    s.model.eq_ignore_ascii_case(model)
                }
            })
        {
            return false;
        }
        self.ships.push(Ship {
            id: format!("{:032x}", rand::random::<u128>()),
            model: model.into(),
            class: class.into(),
            vehicle_type: d["vehicleType"].as_u64().unwrap_or_default() as u8,
            maker: d["maker"].as_str().unwrap_or("").into(),
            label: String::new(),
            kind: "Unclassified".into(),
            expires: String::new(),
            details: Default::default(),
        });
        true
    }
}
impl Hangar {
    // Mark the credit in the same encrypted file as the corrected counters.
    // If SQLite is interrupted after this write, retrying is safe.
    pub fn repair_credit(
        &self,
        token: &str,
        prior: &Totals,
        actual: &Totals,
    ) -> anyhow::Result<()> {
        let mut lock = self.data.lock().unwrap();
        let book = lock
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Hangar unavailable"))?;
        let mut next = book.clone();
        let Some(c) = next
            .filed
            .iter_mut()
            .find(|c| c.token == token && !c.corrected)
        else {
            return Ok(());
        };
        let Some(ship) = next.ships.iter_mut().find(|s| s.id == c.ship) else {
            return Ok(());
        };
        let t = &mut ship.details.totals;
        t.segments = t.segments.saturating_sub(prior.segments);
        t.airborne = t.airborne.saturating_sub(prior.airborne);
        t.measured = t.measured.saturating_sub(prior.measured);
        t.takeoffs = t.takeoffs.saturating_sub(prior.takeoffs);
        t.landings = t.landings.saturating_sub(prior.landings);
        t.jumps = t.jumps.saturating_sub(prior.jumps);
        t.meters = (t.meters - prior.meters).max(0.);
        t.add(actual);
        c.corrected = true;
        self.write(book, next)
            .map_err(|_| anyhow::anyhow!("Could not update existing fleet credit"))
    }
    pub fn credit(
        &self,
        name: &str,
        class: &str,
        id: i64,
        token: String,
        totals: &Totals,
        weapons: Option<Weapons>,
    ) {
        let mut lock = self.data.lock().unwrap();
        let Some(book) = lock.as_mut() else { return };
        let mut next = book.clone();
        let mut matches = next.ships.iter_mut().filter(|s| {
            if !class.is_empty() && !s.class.is_empty() {
                s.class == class
            } else {
                s.model.eq_ignore_ascii_case(name)
            }
        });
        let Some(s) = matches.next() else { return };
        if matches.next().is_some()
            || !s.details.automatic
            || next.filed.iter().any(|c| c.token == token)
        {
            return;
        }
        s.details.totals.add(totals);
        if let Some(observed) = weapons
            && s.details
                .weapons
                .as_ref()
                .is_none_or(|old| old.at <= observed.at)
        {
            s.details.weapons = Some(observed);
        }
        next.filed.push(Credit {
            corrected: true,
            id,
            token,
            ship: s.id.clone(),
        });
        next.filed.sort_by_key(|c| std::cmp::Reverse(c.id));
        next.filed.truncate(200);
        if self.write(book, next).is_err() {
            tracing::warn!("Fleet credit failed. Assign manually in Hangar.");
        }
    }
    pub fn open(mock: bool) -> Self {
        let path = format!(".local/hangar-{}.dpapi", if mock { "mock" } else { "live" });
        let data = match fs::read(&path) {
            Ok(mut bytes) => protect(&mut bytes, false)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .filter(valid),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Book {
                revision: 0,
                discover: true,
                ships: vec![],
                filed: vec![],
            }),
            _ => None,
        };
        Self {
            path,
            data: Mutex::new(data),
        }
    }
    fn write(&self, old: &mut Book, mut next: Book) -> Result<(), StatusCode> {
        if next.revision != old.revision {
            return Err(StatusCode::CONFLICT);
        }
        if !valid(&next) {
            return Err(StatusCode::BAD_REQUEST);
        }
        next.revision += 1;
        let tmp = format!("{}.tmp", self.path);
        let bytes = protect(&mut serde_json::to_vec(&next).unwrap(), true)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        fs::write(&tmp, bytes)
            .and_then(|_| fs::rename(&tmp, &self.path))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        *old = next;
        Ok(())
    }
}
impl Hangar {
    pub fn log_vehicle(&self, app: &App, d: &Value) -> std::io::Result<()> {
        let mut guard = self.data.lock().unwrap();
        let book = guard
            .as_mut()
            .ok_or_else(|| std::io::Error::other("Fleet unavailable"))?;
        let mut next = book.clone();
        if next.discover(d) {
            self.write(book, next)
                .map_err(|_| std::io::Error::other("Fleet save unavailable"))?;
            if let Some(class) = d["vehicleClass"].as_str() {
                app.generator.enqueue(class, false);
            }
        }
        Ok(())
    }
    /// A saved entry by class, or by display name when no class is given:
    /// (model, class, vehicle type). Read-only.
    pub fn lookup(&self, name: &str, class: &str) -> Option<(String, String, u8)> {
        let guard = self.data.lock().ok()?;
        let ship = guard.as_ref()?.ships.iter().find(|s| {
            !s.class.is_empty()
                && if class.is_empty() {
                    s.model.eq_ignore_ascii_case(name)
                } else {
                    s.class.eq_ignore_ascii_case(class)
                }
        })?;
        Some((ship.model.clone(), ship.class.clone(), ship.vehicle_type))
    }
    /// Every entry as (id, model, class).
    pub fn entries(&self) -> Vec<(String, String, String)> {
        let guard = self.data.lock().unwrap();
        let ships = guard.iter().flat_map(|b| &b.ships);
        ships.map(|s| (s.id.clone(), s.model.clone(), s.class.clone())).collect()
    }
    /// Every ship of the player's as (id, name, model, class).
    pub fn mine(&self) -> Vec<(String, String, String, String)> {
        let guard = self.data.lock().unwrap();
        let ships = guard.iter().flat_map(|b| &b.ships).filter(|s| s.kind != "Not mine");
        ships
            .map(|s| {
                let name = if s.label.is_empty() { &s.model } else { &s.label };
                (s.id.clone(), name.clone(), s.model.clone(), s.class.clone())
            })
            .collect()
    }
    /// The ships a cost can belong to, as (model, class), each class once.
    pub fn models(&self) -> Vec<(String, String)> {
        let guard = self.data.lock().unwrap();
        let mut list: Vec<(String, String)> = vec![];
        for s in guard.iter().flat_map(|b| &b.ships) {
            if !s.class.is_empty() && s.kind != "Not mine" && !list.iter().any(|x| x.1 == s.class) {
                list.push((s.model.clone(), s.class.clone()));
            }
        }
        list.sort();
        list
    }
    pub fn unique_class(&self, class: &str) -> bool {
        self.data.lock().unwrap().as_ref().is_some_and(|book| {
            book.ships
                .iter()
                .filter(|s| s.class.eq_ignore_ascii_case(class))
                .count()
                == 1
        })
    }
    pub fn saved_guns(&self, id: &str) -> Option<Vec<String>> {
        let guard = self.data.lock().ok()?;
        Some(
            guard
                .as_ref()?
                .ships
                .iter()
                .find(|s| s.id == id)?
                .details
                .weapons
                .as_ref()?
                .names
                .clone(),
        )
    }
    pub fn preview_model(&self, id: &str) -> Option<(String, String)> {
        let guard = self.data.lock().ok()?;
        let ship = guard
            .as_ref()?
            .ships
            .iter()
            .find(|s| s.id == id && !s.class.is_empty())?;
        Some((ship.class.clone(), ship.model.clone()))
    }
}
fn at_controls(d: &Value) -> bool {
    d["role"] == 1 && matches!(d["vehicleType"].as_u64(), Some(1..=3))
}
pub fn monitor(app: Arc<App>) {
    if let Some(book) = app.hangar.data.lock().unwrap().as_ref() {
        for s in &book.ships {
            app.generator.enqueue(&s.class, false);
        }
    }
    crate::keep::task("hangar seat watch", app, |app| async move {
        let mut rx = app.feed.display.subscribe();
        let mut last = String::new();
        while rx.changed().await.is_ok() {
            let observed = {
                let f = rx.borrow_and_update();
                let d = &f["data"];
                let name = d["ship"].as_str().unwrap_or("");
                // A log-identified seat is display only. The driver log adds those models.
                if f["status"] != "Connected" || !at_controls(d) || d["identity"] == "log" {
                    last.clear();
                    continue;
                }
                let class = d["vehicleClass"].as_str().unwrap_or("");
                let identity = if class.is_empty() { name } else { class };
                if identity == last {
                    continue;
                }
                last = identity.into();
                serde_json::json!({"ship":name,"vehicleClass":d["vehicleClass"],"maker":d["maker"],"role":d["role"],"vehicleType":d["vehicleType"]})
            };
            // Warm the default camera on seat changes even with no browser open.
            // Neither the renderer nor its cache holds the fleet/recorder locks.
            if let Some(class) = observed["vehicleClass"].as_str().filter(|s| !s.is_empty()) {
                let class = class.to_owned();
                let feed = app.feed.clone();
                tokio::spawn(async move {
                    crate::projection::warm(&feed, class).await;
                });
            }
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(book) = state.hangar.data.lock().unwrap().as_mut() {
                    let mut next = book.clone();
                    if next.discover(&observed) && state.hangar.write(book, next).is_err() {
                        tracing::warn!("Could not save detected model");
                    }
                    if let Some(class) = observed["vehicleClass"].as_str()
                        && book
                            .ships
                            .iter()
                            .any(|s| s.class.eq_ignore_ascii_case(class))
                    {
                        state.generator.enqueue(class, false);
                    }
                }
            })
            .await;
        }
    });
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Book>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let result = app
        .hangar
        .data
        .lock()
        .unwrap()
        .clone()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(result))
}
pub async fn save(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(next): Json<Book>,
) -> Result<Json<Book>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut lock = app.hangar.data.lock().unwrap();
    let book = lock.as_mut().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    app.hangar.write(book, next)?;
    for s in &book.ships {
        app.generator.enqueue(&s.class, false);
    }
    Ok(Json(book.clone()))
}
#[test]
fn no_ownership_inference() {
    let mut b = Book {
        revision: 0,
        discover: true,
        ships: vec![],
        filed: vec![],
    };
    let mut d = serde_json::json!({"ship":"A","vehicleClass":"SHIP_A","role":2,"vehicleType":1});
    assert!(!b.discover(&d));
    d["role"] = Value::from(1);
    assert!(b.discover(&d));
    assert_eq!(b.ships[0].kind, "Unclassified");
    b.ships[0].kind = "Not mine".into();
    assert!(!b.discover(&d));
    assert_eq!(b.ships[0].kind, "Not mine");
    d["ship"] = Value::from("A localized");
    assert!(!b.discover(&d));
    for kind in [0, 2, 3, 99] {
        let mut ground = serde_json::json!({"ship":"Rover","vehicleClass":format!("GROUND_{kind}"),"role":3,"vehicleType":kind});
        assert!(!b.discover(&ground));
        ground["role"] = Value::from(1);
        assert_eq!(b.discover(&ground), matches!(kind, 2 | 3));
        if matches!(kind, 2 | 3) {
            assert_eq!(b.ships.last().unwrap().vehicle_type, kind);
        }
        assert!(!b.discover(&ground));
    }
    b.discover = false;
    d["vehicleClass"] = Value::from("SHIP_B");
    assert!(!b.discover(&d));
}

#[test]
fn migrate_and_credit_once() {
    let path = format!(".tools/hangar-test-{}.dpapi", rand::random::<u64>());
    fs::create_dir_all(".tools").unwrap();
    let old:Book=serde_json::from_str(r#"{"revision":8,"discover":true,"ships":[{"id":"owned","model":"A","class":"SHIP_A","maker":"","label":"Blue","kind":"Owned","expires":""}]}"#).unwrap();
    assert!(valid(&old));
    assert!(old.ships[0].details.source.is_empty());
    let h = Hangar {
        path: path.clone(),
        data: Mutex::new(Some(old)),
    };
    let totals = Totals {
        segments: 1,
        airborne: 1000,
        ..Default::default()
    };
    let file = |n| h.credit("A", "SHIP_A", n, format!("{n:032x}"), &totals, None);
    file(1);
    let mutate = |f: fn(&mut Book)| f(h.data.lock().unwrap().as_mut().unwrap());
    mutate(|b| {
        assert!(b.filed.is_empty());
        b.ships[0].details.automatic = true;
    });
    file(1);
    file(1);
    mutate(|b| {
        assert_eq!(b.ships[0].details.totals.airborne, 1000);
        let mut copy = b.ships[0].clone();
        copy.id = "second".into();
        b.ships.push(copy);
    });
    file(2);
    mutate(|b| {
        assert_eq!(b.filed.len(), 1);
        b.filed[0].corrected = false;
    });
    for _ in 0..2 {
        h.repair_credit(
            &format!("{:032x}", 1),
            &totals,
            &Totals {
                segments: 1,
                airborne: 340595,
                jumps: 2,
                ..Default::default()
            },
        )
        .unwrap();
    }
    mutate(|b| {
        assert_eq!(b.ships[0].details.totals.airborne, 340595);
        assert_eq!(b.ships[0].details.totals.jumps, 2);
        assert_eq!(b.ships[1].details.totals.airborne, 1000);
    });
    fs::remove_file(path).unwrap();
}
