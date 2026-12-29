//! Bounded local log reconciliation for vehicle control events missing from the SDK.
use crate::{App, game};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom},
    sync::Arc,
    time::{Duration, Instant},
};

const NAMES: &str = ".local/vehicle-names.json";

/// The vehicle the local log last placed the player in. Shown only while the
/// SDK reports a seat without any vehicle identity of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub ship: String,
    pub class: String,
    pub kind: u8,
}

/// Ground 2 or gravlev 3 for the families this path may add to Hangar.
fn family(class: &str) -> Option<u8> {
    match class.split('_').nth(1)?.to_ascii_lowercase().as_str() {
        "ursa" | "cyclone" | "roc" | "spartan" | "ballista" | "nova" | "centurion" | "ptv"
        | "mule" | "lynx" | "csv" | "atlas" | "mtc" | "storm" => Some(2),
        "pulse" | "nox" | "dragonfly" | "x1" | "hoverquad" => Some(3),
        _ => None,
    }
}
/// A local control token event for any vehicle class: (acquired, class).
fn control(row: &str) -> Option<(bool, String)> {
    let (prefix, line) =
        row.split_once(" [Notice] <Vehicle Control Flow> CVehicleMovementBase::")?;
    if !prefix.starts_with('<') || !prefix.ends_with('>') || prefix.len() > 36 {
        return None;
    }
    let (_, rest) = line.split_once(": Local client node [")?;
    let (node, rest) = rest.split_once("] ")?;
    node.parse::<u64>().ok()?;
    let (acquired, tail) = match rest.strip_prefix("acquiring control token for '") {
        Some(tail) => (true, tail),
        None => (false, rest.strip_prefix("releasing control token for '")?),
    };
    let (vehicle, end) = tail.split_once("' [")?;
    let (class, id) = vehicle.rsplit_once('_')?;
    if !crate::ship_models::valid(class)
        || id.parse::<u64>().ok()? == 0
        || end.split_once(']')?.0 != id
    {
        return None;
    }
    Some((acquired, class.to_owned()))
}
fn parse(row: &str) -> Option<Value> {
    let (_, class) = control(row)?;
    let kind = family(&class)?;
    Some(json!({"ship":class.replace('_'," "),"vehicleClass":class,"role":1,"vehicleType":kind}))
}
/// The game's own vehicle channel notice: (joined, vehicle display name).
pub(crate) fn channel(row: &str) -> Option<(bool, &str)> {
    let (prefix, rest) =
        row.split_once(" [Notice] <SHUDEvent_OnNotification> Added notification \"You have ")?;
    if !prefix.starts_with('<') || !prefix.ends_with('>') || prefix.len() > 36 {
        return None;
    }
    let (joined, rest) = match rest.strip_prefix("joined channel '") {
        Some(rest) => (true, rest),
        None => (false, rest.strip_prefix("left the channel '")?),
    };
    let (label, _) = rest.split_once("'.")?;
    let (name, owner) = label.rsplit_once(" : ")?;
    let name = name.trim();
    if owner.trim().is_empty()
        || !(3..=64).contains(&name.len())
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " -'.".contains(c))
    {
        return None;
    }
    Some((joined, name))
}
/// A class belongs to a channel name when its series code appears in that name.
fn related(name: &str, class: &str) -> bool {
    let plain = |s: &str| {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase()
    };
    class
        .split('_')
        .nth(1)
        .is_some_and(|series| series.len() >= 2 && plain(name).contains(&plain(series)))
}
/// Where the local log last put the player's helmet. The helmet key reads it
/// to tell taking the helmet off, which keeps its hold, from putting it on.
#[derive(Default)]
pub struct Helmet {
    /// "worn", "hip" or "hand". Unknown until the log says.
    pub at: Option<&'static str>,
    pub pressed: Option<Instant>,
}
impl Helmet {
    /// The log needs a moment to answer a press, and the helmet passes through
    /// the hand on its way. Until then the place counts as unknown.
    const SETTLE: Duration = Duration::from_secs(5);
    pub fn known(&self) -> Option<&'static str> {
        if self.pressed.is_some_and(|at| at.elapsed() < Self::SETTLE) {
            return None;
        }
        self.at
    }
    /// The helmet key was just sent. The simulator has no log, so it moves the helmet itself.
    pub fn pressed(&mut self, simulated: bool) {
        self.pressed = Some(Instant::now());
        if simulated {
            self.at = Some(if self.at == Some("worn") {
                "hip"
            } else {
                "worn"
            });
        }
    }
}
#[derive(Default)]
struct Trail {
    tag: String,
    offset: u64,
    channel: Option<String>,
    driving: Option<String>,
    /// Helmets by the port they sit on, as item ids.
    helmets: BTreeMap<String, String>,
    wearer: Option<String>,
    /// Attachment rows for more than one player: the helmet is then anyone's.
    mixed: bool,
    names: BTreeMap<String, String>,
    dirty: bool,
}
impl Trail {
    fn observe(&mut self, row: &str) {
        if let Some((_, name, class, id, port)) = crate::gear::attachment(row) {
            if self.wearer.get_or_insert_with(|| name.to_owned()).as_str() != name {
                self.mixed = true;
            }
            // Whatever sat on this port has been replaced.
            self.helmets.remove(port);
            let helmet = port == "Armor_Helmet"
                || port == "helmethook_attach"
                || class.contains("helmet")
                || self.helmets.values().any(|old| old == id);
            if helmet {
                self.helmets.retain(|_, old| old != id);
                if matches!(
                    port,
                    "Armor_Helmet"
                        | "helmethook_attach"
                        | "weapon_attach_hand_left"
                        | "weapon_attach_hand_right"
                ) {
                    self.helmets.insert(port.to_owned(), id.to_owned());
                }
            }
        } else if let Some((joined, name)) = channel(row) {
            if joined {
                self.channel = Some(name.to_owned());
                self.driving = None;
            } else if self.channel.as_deref() == Some(name) {
                self.channel = None;
                self.driving = None;
            }
        } else if let Some((acquired, class)) = control(row) {
            if acquired {
                self.driving = Some(class.clone());
            } else if self.driving.as_deref() == Some(class.as_str()) {
                self.driving = None;
            }
            // Remember which class answers to the channel's display name.
            if let Some(name) = &self.channel
                && related(name, &class)
                && self.names.get(&name.to_ascii_lowercase()) != Some(&class)
                && (self.names.len() < 200 || self.names.contains_key(&name.to_ascii_lowercase()))
            {
                self.names.insert(name.to_ascii_lowercase(), class);
                self.dirty = true;
            }
        }
    }
    fn helmet(&self) -> Option<&'static str> {
        if self.mixed {
            None
        } else if self.helmets.contains_key("Armor_Helmet") {
            Some("worn")
        } else if self.helmets.contains_key("helmethook_attach") {
            Some("hip")
        } else if self.helmets.is_empty() {
            None
        } else {
            Some("hand")
        }
    }
    /// Resolve the current channel to a class. `saved` looks up Hangar by
    /// display name or class and returns (model, class, vehicle type).
    fn hint(&self, saved: impl Fn(&str, &str) -> Option<(String, String, u8)>) -> Option<Hint> {
        let (name, class) = if let Some(class) = &self.driving {
            (self.channel.clone(), class.clone())
        } else {
            let name = self.channel.as_ref()?;
            let class = self
                .names
                .get(&name.to_ascii_lowercase())
                .cloned()
                .or_else(|| saved(name, "").map(|s| s.1))?;
            (Some(name.clone()), class)
        };
        let entry = saved("", &class);
        let kind = family(&class)
            .or(entry.as_ref().map(|s| s.2).filter(|k| *k > 0))
            .unwrap_or(0);
        Some(Hint {
            ship: entry
                .map(|s| s.0)
                .or(name)
                .unwrap_or_else(|| class.replace('_', " ")),
            class,
            kind,
        })
    }
}
pub(crate) fn header(file: &mut fs::File) -> std::io::Result<String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut head = [0u8; 128];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head)?;
    let mut hash = DefaultHasher::new();
    head.hash(&mut hash);
    Ok(hash.finish().to_string())
}
/// Follow vehicle channel notices from the current log to keep the seat hint.
/// The offset lives in memory, so a restart rebuilds the hint from the log.
fn follow(app: &App, trail: &mut Trail) -> std::io::Result<()> {
    let mut file = fs::File::open(game::log())?;
    let len = file.metadata()?.len();
    if len < 128 {
        return Ok(());
    }
    let tag = header(&mut file)?;
    if trail.tag != tag || trail.offset > len {
        trail.tag = tag;
        trail.offset = len.saturating_sub(32 * 1024 * 1024);
        trail.channel = None;
        trail.driving = None;
        trail.helmets.clear();
        trail.wearer = None;
        trail.mixed = false;
    }
    for _ in 0..8 {
        if trail.offset >= len {
            break;
        }
        file.seek(SeekFrom::Start(trail.offset))?;
        let mut buf = vec![];
        (&mut file)
            .take((len - trail.offset).min(4 * 1024 * 1024))
            .read_to_end(&mut buf)?;
        let Some(last) = buf.iter().rposition(|c| *c == b'\n') else {
            break;
        };
        for row in String::from_utf8_lossy(&buf[..=last]).lines() {
            trail.observe(row);
        }
        trail.offset += last as u64 + 1;
    }
    if trail.dirty {
        trail.dirty = false;
        let _ = fs::write(NAMES, serde_json::to_vec(&trail.names).unwrap_or_default());
    }
    app.feed.helmet.lock().unwrap().at = trail.helmet();
    let hint = trail.hint(|name, class| app.hangar.lookup(name, class));
    let mut seat = app.feed.seat.lock().unwrap();
    if *seat != hint {
        *seat = hint;
    }
    Ok(())
}
fn poll(app: &App) -> std::io::Result<()> {
    let mut file = fs::File::open(game::log())?;
    let len = file.metadata()?.len();
    let cursor = ".local/driver-cursor";
    // On first installation, recover the most recently rotated session too.
    if !std::path::Path::new(cursor).exists()
        && let Ok(files) = fs::read_dir(game::old_logs())
        && let Some((_, path)) = files
            .flatten()
            .filter_map(|f| {
                let name = f.file_name();
                let name = name.to_str()?;
                if !name.starts_with("Game Build(")
                    || !name.ends_with(".log")
                    || !f.file_type().ok()?.is_file()
                {
                    return None;
                }
                let stamp = f.metadata().ok()?.modified().ok()?;
                (stamp.elapsed().ok()?.as_secs() < 86400).then(|| (stamp, f.path()))
            })
            .max_by_key(|v| v.0)
        && let Ok(old) = fs::File::open(path)
    {
        let mut bytes = Vec::new();
        old.take(16 * 1024 * 1024).read_to_end(&mut bytes)?;
        for d in String::from_utf8_lossy(&bytes).lines().filter_map(parse) {
            app.hangar.log_vehicle(app, &d)?
        }
    }
    if len < 128 {
        return Ok(());
    }
    let tag = header(&mut file)?;
    let offset = fs::read_to_string(cursor)
        .ok()
        .and_then(|s| {
            let (old, n) = s.split_once(' ')?;
            if old != tag {
                return None;
            }
            n.parse::<u64>().ok()
        })
        .filter(|x| *x <= len)
        .unwrap_or(0);
    if len == offset {
        return Ok(());
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![];
    file.take((len - offset).min(4 * 1024 * 1024))
        .read_to_end(&mut buf)?;
    let Some(last) = buf.iter().rposition(|c| *c == b'\n') else {
        return Ok(());
    };
    for d in String::from_utf8_lossy(&buf[..=last])
        .lines()
        .filter_map(parse)
    {
        app.hangar.log_vehicle(app, &d)?;
    }
    fs::write(cursor, format!("{tag} {}", offset + last as u64 + 1))
}
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    tokio::spawn(async move {
        let mut trail = Trail {
            names: fs::read(NAMES)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<BTreeMap<String, String>>(&bytes).ok())
                .map(|names| {
                    names
                        .into_iter()
                        .filter(|(name, class)| {
                            name.len() <= 64 && crate::ship_models::valid(class)
                        })
                        .take(200)
                        .collect()
                })
                .unwrap_or_default(),
            ..Default::default()
        };
        let mut tick = 0u8;
        loop {
            let state = app.clone();
            // Seat hints follow every second. Fleet reconciliation keeps its slower pace.
            let fleet = tick == 0;
            tick = (tick + 1) % 3;
            trail = tokio::task::spawn_blocking(move || {
                let _ = follow(&state, &mut trail);
                if fleet {
                    let _ = poll(&state);
                }
                trail
            })
            .await
            .unwrap_or_default();
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
}
#[test]
fn helmet_place() {
    let row = |name: &str, class: &str, id: u64, port: &str| {
        format!(
            "<2026-12-22T17:51:06.109Z> [Notice] <AttachmentReceived> Player[{name}] Attachment[{class}_{id}, {class}, {id}] Status[persistent] Port[{port}] Elapsed[1.0] [Team_CoreGameplayFeatures][Inventory]"
        )
    };
    let mut trail = Trail::default();
    assert_eq!(trail.helmet(), None);
    let step = |trail: &mut Trail, class: &str, id: u64, port: &str| {
        trail.observe(&row("Pilot", class, id, port));
        trail.helmet()
    };
    let helm = "rrs_specialist_heavy_helmet_01_03_11";
    // A rifle in the hand says nothing about the helmet.
    assert_eq!(
        step(
            &mut trail,
            "behr_rifle_ballistic_01",
            7,
            "weapon_attach_hand_right"
        ),
        None
    );
    assert_eq!(step(&mut trail, helm, 9, "Armor_Helmet"), Some("worn"));
    assert_eq!(
        step(&mut trail, helm, 9, "weapon_attach_hand_left"),
        Some("hand")
    );
    assert_eq!(step(&mut trail, helm, 9, "helmethook_attach"), Some("hip"));
    // A second helmet on the head wins over the one on the hip.
    assert_eq!(
        step(
            &mut trail,
            "rsi_odyssey_undersuit_helmet_01_01_01",
            5,
            "Armor_Helmet"
        ),
        Some("worn")
    );
    assert_eq!(step(&mut trail, helm, 9, "Armor_Helmet"), Some("worn"));
    assert_eq!(
        step(&mut trail, helm, 9, "weapon_attach_hand_right"),
        Some("hand")
    );
    // Something else takes that hand, or the helmet is stored: no longer known.
    assert_eq!(
        step(
            &mut trail,
            "behr_rifle_ballistic_01",
            7,
            "weapon_attach_hand_right"
        ),
        None
    );
    assert_eq!(step(&mut trail, helm, 9, "helmethook_attach"), Some("hip"));
    assert_eq!(step(&mut trail, helm, 9, "backpack"), None);
    assert_eq!(step(&mut trail, helm, 9, "Armor_Helmet"), Some("worn"));
    // Rows for a second player make the helmet anyone's, so the hold stays.
    trail.observe(&row("Other", helm, 11, "helmethook_attach"));
    assert_eq!(trail.helmet(), None);
    // A press hides the place until the log has had time to answer.
    let mut helmet = Helmet {
        at: Some("hip"),
        pressed: None,
    };
    assert_eq!(helmet.known(), Some("hip"));
    helmet.pressed(false);
    assert_eq!((helmet.known(), helmet.at), (None, Some("hip")));
    helmet.pressed(true);
    assert_eq!(helmet.at, Some("worn"));
}
#[test]
fn local_only() {
    let row = "<2026-12-21T05:12:59.673Z> [Notice] <Vehicle Control Flow> CVehicleMovementBase::ClearDriver: Local client node [17] releasing control token for 'RSI_Ursa_Medivac_123' [123]";
    let d = parse(row).unwrap();
    assert_eq!(d["vehicleClass"], "RSI_Ursa_Medivac");
    assert_eq!(d["vehicleType"], 2);
    for wrong in [
        row.replace("Local", "Remote"),
        row.replace("[123]", "[12]"),
        row.replace("Ursa", "Aurora"),
        "You have joined channel 'RSI Ursa Medivac'".into(),
    ] {
        assert!(parse(&wrong).is_none());
    }
}
#[test]
fn seat_hint_from_channel() {
    let join = |name: &str| {
        format!("<2026-12-21T15:56:51.089Z> [Notice] <SHUDEvent_OnNotification> Added notification \"You have joined channel '{name} : Pilot'.")
    };
    let leave = |name: &str| join(name).replace("joined channel", "left the channel");
    let release = |class: &str| {
        format!("<2026-12-21T15:59:22.168Z> [Notice] <Vehicle Control Flow> CVehicleMovementBase::ClearDriver: Local client node [17] releasing control token for '{class}_123' [123] [Team_CGP4][Vehicle]")
    };
    assert_eq!(channel(&join("RSI Ursa Medivac")), Some((true, "RSI Ursa Medivac")));
    assert_eq!(
        channel(&leave("Aegis Reclaimer Teach's Special")),
        Some((false, "Aegis Reclaimer Teach's Special"))
    );
    for wrong in [
        "You have joined channel 'RSI Ursa Medivac : Pilot'.".to_owned(),
        join("RSI Ursa Medivac").replace("[Notice]", "[Chat]"),
        join("<script>"),
        join("ab"),
    ] {
        assert!(channel(&wrong).is_none(), "{wrong}");
    }
    assert!(related("Drake Clipper Wikelo War Special", "DRAK_Clipper_Collector_Military"));
    assert!(related("Anvil F7C Hornet Mk II", "ANVL_Hornet_F7C_Mk2"));
    assert!(!related("RSI Ursa Medivac", "ORIG_X1_Velocity"));
    let none = |_: &str, _: &str| None;
    let mut trail = Trail::default();
    assert!(trail.hint(none).is_none());
    // A saved Hangar entry resolves the channel name on entry, before any exit.
    trail.observe(&join("RSI Ursa Medivac"));
    assert!(trail.hint(none).is_none());
    let saved = |name: &str, class: &str| {
        (name.eq_ignore_ascii_case("rsi ursa medivac") || class == "RSI_Ursa_Medivac")
            .then(|| ("RSI Ursa Medivac".to_owned(), "RSI_Ursa_Medivac".to_owned(), 0))
    };
    let hint = trail.hint(saved).unwrap();
    assert_eq!(
        (hint.ship.as_str(), hint.class.as_str(), hint.kind),
        ("RSI Ursa Medivac", "RSI_Ursa_Medivac", 2)
    );
    // Leaving the driver seat teaches the name. The hint then survives retaking
    // the seat, with or without a Hangar entry.
    trail.observe(&release("RSI_Ursa_Medivac"));
    assert_eq!(trail.hint(none).unwrap().class, "RSI_Ursa_Medivac");
    assert!(trail.dirty);
    // A display name that differs from its class is never guessed.
    trail.observe(&join("Tumbril Cyclone"));
    assert!(trail.hint(none).is_none());
    trail.observe(&release("TMBL_Cyclone"));
    let hint = trail.hint(none).unwrap();
    assert_eq!(
        (hint.ship.as_str(), hint.class.as_str(), hint.kind),
        ("Tumbril Cyclone", "TMBL_Cyclone", 2)
    );
    // An unrelated release never renames the channel, and leaving clears it.
    trail.observe(&join("Aegis Avenger Titan"));
    trail.observe(&release("RSI_Ursa_Medivac"));
    assert!(trail.hint(none).is_none());
    trail.observe(&leave("RSI Ursa Medivac"));
    assert_eq!(trail.channel.as_deref(), Some("Aegis Avenger Titan"));
    trail.observe(&leave("Aegis Avenger Titan"));
    assert!(trail.channel.is_none() && trail.hint(saved).is_none());
}
