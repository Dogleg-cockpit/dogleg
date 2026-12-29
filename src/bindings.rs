//! The player's key bindings, read in place: the overrides the game saves in
//! actionmaps.xml laid over the game's own default profile. Dogleg never
//! writes either file.
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
    time::{Duration, Instant, SystemTime},
};

/// How the Bindings view draws each stick, and which action maps belong to
/// which mode of play.
static STICKS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../sticks.json")).expect("valid sticks"));

pub const DIR: &str = ".local/bindings";

/// Where the plain copy of the game's default profile is kept.
pub fn plain() -> PathBuf {
    Path::new(DIR).join("defaultProfile.xml")
}
/// One XML tag with its attributes. Text between tags is never needed here.
struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, String)>,
    /// `</name>`
    close: bool,
    /// `<name ... />`
    empty: bool,
}
impl Tag<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}
fn decode(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_owned();
    }
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
/// A scanner for the machine-written XML the game saves. Comments,
/// declarations and text are skipped. Malformed input ends the scan.
fn tags(text: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            rest = &rest[rest.find('<')? + 1..];
            if let Some(tail) = rest.strip_prefix("!--") {
                rest = &tail[tail.find("-->")? + 3..];
                continue;
            }
            if rest.starts_with('?') || rest.starts_with('!') {
                rest = &rest[rest.find('>')? + 1..];
                continue;
            }
            let close = rest.starts_with('/');
            let body = rest.trim_start_matches('/');
            let end = body
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .unwrap_or(body.len());
            let name = &body[..end];
            let mut cursor = &body[end..];
            let mut attrs = Vec::new();
            let empty = loop {
                cursor = cursor.trim_start();
                if let Some(tail) = cursor.strip_prefix("/>") {
                    cursor = tail;
                    break true;
                }
                if let Some(tail) = cursor.strip_prefix('>') {
                    cursor = tail;
                    break false;
                }
                let eq = cursor.find('=')?;
                let key = cursor[..eq].trim();
                let value = cursor[eq + 1..].trim_start();
                let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
                let len = value[1..].find(quote)?;
                attrs.push((key, decode(&value[1..1 + len])));
                cursor = &value[len + 2..];
            };
            rest = cursor;
            return Some(Tag {
                name,
                attrs,
                close,
                empty,
            });
        }
    })
}

/// Which kind of device a binding belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Keyboard,
    Mouse,
    Joystick,
    Gamepad,
}
const KINDS: [(Kind, &str, &str); 4] = [
    (Kind::Keyboard, "keyboard", "kb"),
    (Kind::Mouse, "mouse", "mo"),
    (Kind::Joystick, "joystick", "js"),
    (Kind::Gamepad, "gamepad", "gp"),
];

#[derive(Default, Clone, Debug)]
struct Action {
    id: String,
    label: String,
    mode: String,
    /// The game's default inputs per kind, in `KINDS` order.
    inputs: [Vec<String>; 4],
}
#[derive(Default, Debug)]
struct Map {
    id: String,
    label: String,
    actions: Vec<Action>,
}
fn blank(input: &str) -> bool {
    input.trim().is_empty()
}
/// How the action answers a key: the profile's own activation mode, or the
/// flags that stand in for one.
fn mode(tag: &Tag) -> String {
    if let Some(m) = tag.get("activationMode") {
        return m.to_ascii_lowercase();
    }
    let on = |k| tag.get(k) == Some("1");
    match (on("onPress"), on("onHold"), on("onRelease")) {
        (false, true, _) => "hold",
        (true, true, _) => "press and hold",
        (true, false, true) => "press and release",
        (true, false, false) => "press",
        (false, false, true) => "release",
        _ => "",
    }
    .to_owned()
}
/// The game's default profile: every action map with its actions.
fn defaults(text: &str) -> Vec<Map> {
    let mut maps: Vec<Map> = Vec::new();
    let (mut inside, mut open, mut device) = (false, false, None::<usize>);
    for tag in tags(text) {
        match (tag.name, tag.close) {
            ("actionmap", false) => {
                inside = !tag.empty;
                maps.push(Map {
                    id: tag.get("name").unwrap_or_default().to_owned(),
                    label: tag.get("UILabel").unwrap_or_default().to_owned(),
                    actions: Vec::new(),
                });
            }
            ("actionmap", true) => inside = false,
            ("action", false) if inside => {
                let mut action = Action {
                    id: tag.get("name").unwrap_or_default().to_owned(),
                    label: tag.get("UILabel").unwrap_or_default().to_owned(),
                    mode: mode(&tag),
                    ..Default::default()
                };
                for (slot, (_, name, _)) in KINDS.iter().enumerate() {
                    if let Some(input) = tag.get(name).filter(|v| !blank(v)) {
                        action.inputs[slot].push(input.trim().to_ascii_lowercase());
                    }
                }
                open = !tag.empty;
                if let Some(map) = maps.last_mut() {
                    map.actions.push(action);
                }
            }
            ("action", true) => (open, device) = (false, None),
            (name, false) if open => {
                // A device element either carries its input itself or lists
                // several in `inputdata` children.
                let slot = KINDS.iter().position(|(_, n, _)| *n == name);
                let target = slot.or(if name == "inputdata" { device } else { None });
                if slot.is_some() && !tag.empty {
                    device = slot;
                }
                let action = maps.last_mut().and_then(|m| m.actions.last_mut());
                if let (Some(slot), Some(action)) = (target, action) {
                    if let Some(input) = tag.get("input").filter(|v| !blank(v)) {
                        action.inputs[slot].push(input.trim().to_ascii_lowercase());
                    }
                    if action.mode.is_empty() && target == Some(0) {
                        action.mode = mode(&tag);
                    }
                }
            }
            (name, true) if KINDS.iter().any(|(_, n, _)| *n == name) => device = None,
            _ => {}
        }
    }
    maps
}

/// One line the player changed in the game's keybinding menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Rebind {
    pub kind: Kind,
    /// The device number the game gave it, such as 3 in `js3_`.
    pub device: u8,
    /// Empty when the player cleared the binding.
    pub input: String,
    /// Set when the line carries its own activation, such as a double tap.
    pub special: bool,
}
#[derive(Default, Debug)]
struct Overrides {
    /// Keyed by "map/action".
    rebinds: HashMap<String, Vec<Rebind>>,
    devices: Vec<(Kind, u8, String, Option<String>)>,
}
fn rebind(tag: &Tag) -> Option<Rebind> {
    let raw = tag.get("input")?;
    let (head, input) = raw.split_once('_')?;
    let split = head.find(|c: char| c.is_ascii_digit())?;
    let kind = KINDS.iter().find(|(_, _, p)| *p == &head[..split])?.0;
    Some(Rebind {
        kind,
        device: head[split..].parse().ok()?,
        input: input.trim().to_ascii_lowercase(),
        special: tag
            .attrs
            .iter()
            .any(|(k, _)| !k.eq_ignore_ascii_case("input")),
    })
}
/// "Stick {3201231D-0000-0000-0000-504944564944}" is product 3201 of vendor
/// 231D. Gives "231d:3201", the way the stick reader names a device.
fn hid(product: &str) -> Option<String> {
    let id = product.split_once('{')?.1.split_once('}')?.0;
    let (ids, rest) = (id.get(..8)?, id.get(8..)?);
    if !rest.eq_ignore_ascii_case("-0000-0000-0000-504944564944")
        || !ids.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Some(format!("{}:{}", &ids[4..], &ids[..4]).to_ascii_lowercase())
}
fn overrides(text: &str) -> Overrides {
    let mut out = Overrides::default();
    let (mut map, mut action) = (String::new(), String::new());
    for tag in tags(text) {
        match (tag.name, tag.close) {
            ("options", false) => {
                let kind = KINDS.iter().find(|(_, n, _)| Some(*n) == tag.get("type"));
                let number = tag.get("instance").and_then(|n| n.parse().ok());
                // "VKBsim Gladiator EVO  {0200231D-...}" keeps only its name.
                let product = tag
                    .get("Product")
                    .map(|p| p.split('{').next().unwrap_or(p).trim().to_owned())
                    .filter(|p| !p.is_empty());
                if let (Some((kind, _, _)), Some(number), Some(product)) = (kind, number, product) {
                    let hid = tag.get("Product").and_then(hid);
                    out.devices.push((*kind, number, product, hid));
                }
            }
            ("actionmap", false) => map = tag.get("name").unwrap_or_default().to_owned(),
            ("action", false) => action = tag.get("name").unwrap_or_default().to_owned(),
            ("rebind", false) => {
                if let Some(line) = rebind(&tag) {
                    out.rebinds
                        .entry(format!("{map}/{action}"))
                        .or_default()
                        .push(line);
                }
            }
            _ => {}
        }
    }
    out
}

/// What one kind of device does for an action once overrides are applied.
#[derive(Debug, PartialEq)]
pub enum Bound {
    /// The player's own binding. Joystick inputs keep their device number.
    Yours(Vec<(u8, String)>, bool),
    /// The game's default, untouched.
    Game(Vec<String>),
    /// The player removed the default.
    Cleared,
    None,
}

/// Whether this is the game's whole default profile and not a part of it.
pub fn whole(text: &str) -> bool {
    defaults(text).iter().map(|m| m.actions.len()).sum::<usize>() >= 100
}
pub fn stamp(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .ok()
        .filter(|m| m.is_file() && m.len() <= 64 << 20)
        .and_then(|m| m.modified().ok())
}
pub fn read(path: &Path) -> Option<String> {
    stamp(path)?;
    fs::read(path)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}
#[derive(Default)]
struct Loaded {
    checked: Option<Instant>,
    stamps: [Option<SystemTime>; 3],
    maps: Arc<Vec<Map>>,
    overrides: Arc<Overrides>,
    labels: Arc<HashMap<String, String>>,
}
/// The binding files and a cache of what they hold. Each file is read again
/// only after it changes, so a rebind in the game shows up within seconds.
#[derive(Default)]
pub struct Book {
    /// The player's actionmaps.xml.
    profile: Option<PathBuf>,
    /// The game's default profile as plain XML.
    defaults: Option<PathBuf>,
    labels: Option<PathBuf>,
    cache: Mutex<Loaded>,
}
type View = (Arc<Vec<Map>>, Arc<Overrides>, Arc<HashMap<String, String>>);
impl Book {
    /// The LIVE files beside the build manifest named in the configuration.
    pub fn live(manifest: &str, profile: Option<&str>) -> Self {
        let live = Path::new(manifest).parent().unwrap_or(Path::new("."));
        Self {
            profile: Some(profile.map_or_else(
                || live.join("user/client/0/Profiles/default/actionmaps.xml"),
                PathBuf::from,
            )),
            defaults: Some(Path::new(DIR).join("defaultProfile.xml")),
            labels: Some(crate::names::ini()),
            cache: Default::default(),
        }
    }
    /// Named files only, for the simulator and tests. The game folder is never read.
    pub fn files(profile: Option<PathBuf>, defaults: Option<PathBuf>) -> Self {
        // A text file beside the sample profile names the actions, when there is one.
        let labels = defaults
            .as_deref()
            .and_then(Path::parent)
            .map(|dir| dir.join("global.ini"));
        Self {
            profile,
            defaults,
            labels,
            cache: Default::default(),
        }
    }
    fn view(&self) -> View {
        let mut cache = self.cache.lock().unwrap();
        if cache
            .checked
            .is_none_or(|at| at.elapsed() > Duration::from_secs(2))
        {
            let paths = [&self.defaults, &self.profile, &self.labels];
            let stamps = paths.map(|p| p.as_deref().and_then(stamp));
            let first = cache.checked.is_none();
            if first || stamps[0] != cache.stamps[0] {
                let text = self.defaults.as_deref().and_then(read);
                cache.maps = Arc::new(text.map(|t| defaults(&t)).unwrap_or_default());
            }
            if first || stamps[1] != cache.stamps[1] {
                let text = self.profile.as_deref().and_then(read);
                cache.overrides = Arc::new(text.map(|t| overrides(&t)).unwrap_or_default());
            }
            if first || stamps[2] != cache.stamps[2] || stamps[0] != cache.stamps[0] {
                let wanted: HashSet<String> = cache
                    .maps
                    .iter()
                    .flat_map(|m| m.actions.iter().map(|a| &a.label).chain([&m.label]))
                    .filter_map(|l| l.strip_prefix('@'))
                    .map(str::to_ascii_lowercase)
                    .collect();
                let text = self.labels.as_deref().and_then(read);
                cache.labels = Arc::new(text.map(|t| labels(&t, &wanted)).unwrap_or_default());
            }
            cache.stamps = stamps;
            cache.checked = Some(Instant::now());
        }
        (
            cache.maps.clone(),
            cache.overrides.clone(),
            cache.labels.clone(),
        )
    }
    /// The keyboard binding in force for one action. `None` when neither the
    /// player's file nor the default profile says anything about it.
    pub fn keyboard(&self, map: &str, action: &str) -> Option<Bound> {
        let (maps, overrides, _) = self.view();
        let default = maps
            .iter()
            .find(|m| m.id == map)
            .and_then(|m| m.actions.iter().find(|a| a.id == action));
        let lines = overrides.rebinds.get(&format!("{map}/{action}"));
        match bound(Kind::Keyboard, default, lines) {
            Bound::None if default.is_none() => None,
            other => Some(other),
        }
    }
    /// Everything the Bindings view shows.
    pub fn snapshot(&self) -> Value {
        let (maps, overrides, labels) = self.view();
        let name = |raw: &str, id: &str| named(&labels, raw, id);
        let mut seen = HashSet::new();
        let mut groups = Vec::new();
        for map in maps.iter() {
            let mut rows = Vec::new();
            for action in &map.actions {
                let key = format!("{}/{}", map.id, action.id);
                let lines = overrides.rebinds.get(&key);
                seen.insert(key);
                // The game's own menu lists only labelled actions. One the
                // player has bound all the same still belongs here.
                if action.label.is_empty() && lines.is_none() {
                    continue;
                }
                rows.push(row(
                    &action.id,
                    name(&action.label, &action.id),
                    &action.mode,
                    Some(action),
                    lines,
                ));
            }
            if !rows.is_empty() {
                groups.push(json!({"id":map.id,"label":name(&map.label,&map.id),"actions":rows}));
            }
        }
        // Bindings for actions the default profile does not list, which is
        // every binding when the default profile could not be read.
        let mut extra: Vec<_> = overrides
            .rebinds
            .iter()
            .filter(|(key, _)| !seen.contains(*key))
            .collect();
        extra.sort_by(|a, b| a.0.cmp(b.0));
        for (key, lines) in extra {
            let (map, action) = key.split_once('/').unwrap_or(("", key));
            let item = row(action, readable(action), "", None, Some(lines));
            match groups.iter_mut().find(|g| g["id"] == map) {
                Some(group) => group["actions"].as_array_mut().unwrap().push(item),
                None => groups.push(json!({"id":map,"label":readable(map),"actions":[item]})),
            }
        }
        for group in &mut groups {
            if let Some(rows) = group["actions"].as_array_mut() {
                settle(rows);
            }
        }
        let devices: Vec<_> = overrides
            .devices
            .iter()
            .map(|(kind, number, product, hid)| {
                let short = KINDS.iter().find(|(k, _, _)| k == kind).unwrap().2;
                json!({"id":format!("{short}{number}"),"kind":short,"name":product,"hid":hid})
            })
            .collect();
        let reference = reference(&groups, &devices);
        json!({
            "profile": self.profile.as_deref().is_some_and(|p| stamp(p).is_some()),
            "defaults": !maps.is_empty(),
            "devices": devices,
            "groups": groups,
            "reference": reference,
        })
    }
}
fn bound(kind: Kind, default: Option<&Action>, lines: Option<&Vec<Rebind>>) -> Bound {
    let slot = KINDS.iter().position(|(k, _, _)| *k == kind).unwrap();
    let mine: Vec<_> = lines
        .into_iter()
        .flatten()
        .filter(|r| r.kind == kind)
        .collect();
    let game = default.map(|a| a.inputs[slot].clone()).unwrap_or_default();
    if mine.is_empty() {
        return if game.is_empty() {
            Bound::None
        } else {
            Bound::Game(game)
        };
    }
    let set: Vec<_> = mine
        .iter()
        .filter(|r| !r.input.is_empty())
        .map(|r| (r.device, r.input.clone()))
        .collect();
    if set.is_empty() {
        // Clearing a binding the game never had changes nothing.
        return if game.is_empty() {
            Bound::None
        } else {
            Bound::Cleared
        };
    }
    Bound::Yours(set, mine.iter().any(|r| r.special))
}
/// How an input reads on the page: "Left Alt + F5", "Left Shift + Button 14",
/// "Hat 1 up", "X axis". A name nobody has listed is shown as the game spells it.
fn text(kind: Kind, input: &str) -> String {
    if kind == Kind::Keyboard
        && let Ok((_, text)) = crate::bridge::chord(input)
    {
        return text;
    }
    input
        .split('+')
        .map(|part| part_name(kind, part.trim()))
        .collect::<Vec<_>>()
        .join(" + ")
}
fn part_name(kind: Kind, part: &str) -> String {
    // The game marks a part from another device, such as "kb_lalt".
    let (kind, part) = match part.split_once('_') {
        Some(("kb", rest)) => (Kind::Keyboard, rest),
        Some(("gp", rest)) => (Kind::Gamepad, rest),
        _ => (kind, part),
    };
    let side = |c: &str| if c == "l" { "Left" } else { "Right" };
    let number = |rest: &str| rest.parse::<u16>().ok().filter(|n| *n > 0);
    // A key held with a stick button is a keyboard key, on any device.
    let modifier = matches!(part, "lalt" | "ralt" | "lctrl" | "rctrl" | "lshift" | "rshift");
    if kind == Kind::Keyboard || modifier {
        let key = crate::bridge::pretty(part);
        if key != part {
            return key;
        }
    }
    if let Some(n) = part.strip_prefix("button").and_then(number) {
        return format!("Button {n}");
    }
    if let Some((n, way)) = part
        .strip_prefix("hat")
        .and_then(|rest| rest.split_once('_'))
        .and_then(|(n, way)| Some((number(n)?, way)))
        && matches!(way, "up" | "down" | "left" | "right")
    {
        return format!("Hat {n} {way}");
    }
    if let Some(n) = part.strip_prefix("slider").and_then(number) {
        return format!("Slider {n}");
    }
    if let Some(n) = part.strip_prefix("mouse").and_then(number) {
        return format!("Mouse {n}");
    }
    match part {
        "mwheel_up" => return "Wheel up".into(),
        "mwheel_down" => return "Wheel down".into(),
        "maxis_x" => return "Mouse X".into(),
        "maxis_y" => return "Mouse Y".into(),
        "maxis_z" => return "Mouse wheel".into(),
        "pause" => return "Pause".into(),
        _ => {}
    }
    if kind == Kind::Joystick {
        if let "x" | "y" | "z" = part {
            return format!("{} axis", part.to_ascii_uppercase());
        }
        if let Some(axis @ ("x" | "y" | "z")) = part.strip_prefix("rot") {
            return format!("Rot {} axis", axis.to_ascii_uppercase());
        }
    }
    if kind == Kind::Gamepad {
        if let "a" | "b" | "x" | "y" = part {
            return part.to_ascii_uppercase();
        }
        for (name, label) in [("thumb", "stick"), ("shoulder", "bumper"), ("trigger", "trigger")] {
            let Some(rest) = part.strip_prefix(name) else {
                continue;
            };
            let (hand, rest) = rest.split_at(rest.len().min(1));
            if hand != "l" && hand != "r" {
                continue;
            }
            let tail = match (name, rest) {
                ("thumb", "") => " click".to_owned(),
                ("thumb", "x" | "y") => format!(" {}", rest.to_ascii_uppercase()),
                ("thumb", "_up" | "_down" | "_left" | "_right") => rest.replace('_', " "),
                ("shoulder", "") | ("trigger", "_btn") => String::new(),
                _ => continue,
            };
            return format!("{} {label}{tail}", side(hand));
        }
        if let Some(way @ ("up" | "down" | "left" | "right")) = part.strip_prefix("dpad_") {
            return format!("D-pad {way}");
        }
        if let "back" | "start" = part {
            return format!("{}{}", part[..1].to_ascii_uppercase(), &part[1..]);
        }
    }
    part.replace('_', " ")
}
fn row(
    id: &str,
    label: String,
    mode: &str,
    default: Option<&Action>,
    lines: Option<&Vec<Rebind>>,
) -> Value {
    let mut out = json!({"id":id,"label":label,"mode":mode});
    let mut any = false;
    for (kind, _, short) in KINDS {
        let cell = match bound(kind, default, lines) {
            Bound::Yours(set, _) => {
                any = true;
                let inputs: Vec<_> = set
                    .iter()
                    .map(|(device, input)| {
                        json!({"device":format!("{short}{device}"),"input":input,"text":text(kind,input)})
                    })
                    .collect();
                json!({"from":"you","inputs":inputs})
            }
            Bound::Game(list) => {
                any = true;
                let inputs: Vec<_> = list
                    .iter()
                    .map(|input| {
                        let mut one = json!({"input":input,"text":text(kind,input)});
                        // The game's stock stick layout belongs to stick 1.
                        if kind == Kind::Joystick {
                            one["device"] = json!("js1");
                        }
                        one
                    })
                    .collect();
                json!({"from":"game","inputs":inputs})
            }
            Bound::Cleared => json!({"from":"cleared"}),
            Bound::None => continue,
        };
        out[short] = cell;
    }
    out["unbound"] = json!(!any);
    out
}
/// What an action does to the control it shares with its siblings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    /// The action alone, such as "Pitch" or "Lights".
    Base,
    Axis,
    Plus,
    Minus,
    Toggle,
    On,
    Off,
}
/// The control an action belongs to and its part in it. The game lists one
/// control several times: "Mining Laser Power" as an axis, and again as an
/// increase and a decrease. A player binds one way and leaves the rest empty.
fn family(id: &str, ids: &HashSet<&str>) -> (String, Role) {
    let words: Vec<&str> = id.split('_').collect();
    let without = |skip: usize, put: Option<&str>| -> String {
        let mut out: Vec<&str> = Vec::new();
        for (i, word) in words.iter().enumerate() {
            if i != skip {
                out.push(word);
            } else if let Some(put) = put {
                out.push(put);
            }
        }
        out.join("_")
    };
    // "Pitch up" belongs to "Pitch", and "Strafe up" to "Strafe vertical".
    for (i, word) in words.iter().enumerate() {
        let (axis, role) = match *word {
            "up" => ("vertical", Role::Plus),
            "down" => ("vertical", Role::Minus),
            "right" => ("lateral", Role::Plus),
            "left" => ("lateral", Role::Minus),
            "forward" => ("longitudinal", Role::Plus),
            "back" | "backward" => ("longitudinal", Role::Minus),
            _ => continue,
        };
        let base = without(i, None);
        if ids.contains(base.as_str()) {
            return (base, role);
        }
        let named = without(i, Some(axis));
        if ids.contains(named.as_str()) {
            return (named, role);
        }
        let last = i + 1 == words.len();
        if last
            && matches!(*word, "up" | "down")
            && ["_abs", "_rel", "_increment"]
                .iter()
                .any(|end| ids.contains(format!("{base}{end}").as_str()))
        {
            return (base, role);
        }
    }
    let last = words.len().saturating_sub(1);
    let (mut value, mut switch) = (None, None);
    let mut rest: Vec<&str> = Vec::new();
    for (i, word) in words.iter().enumerate() {
        match *word {
            "increase" | "inc" | "increment" => value = Some(Role::Plus),
            "decrease" | "dec" | "decrement" => value = Some(Role::Minus),
            "in" if i == last => value = Some(Role::Plus),
            "out" if i == last => value = Some(Role::Minus),
            "rel" | "abs" => value = value.or(Some(Role::Axis)),
            "toggle" | "hold" => switch = Some(Role::Toggle),
            "enable" | "deploy" => switch = switch.or(Some(Role::On)),
            "disable" | "retract" => switch = switch.or(Some(Role::Off)),
            "on" if i == last => switch = switch.or(Some(Role::On)),
            "off" if i == last => switch = switch.or(Some(Role::Off)),
            _ => rest.push(word),
        }
    }
    match (value, switch) {
        // "Zoom (abs.) toggle" switches a mode. It is no part of the axis.
        (Some(_), Some(_)) | (None, None) => (id.to_owned(), Role::Base),
        (Some(role), None) => (rest.join("_"), role),
        (None, Some(role)) => {
            // "Power set shields on" is the same switch as "Power toggle shields".
            if matches!(role, Role::On | Role::Off) {
                rest.retain(|w| *w != "set");
            }
            (rest.join("_"), role)
        }
    }
}
/// Whether a row has a binding a keyboard, mouse or stick player can reach.
fn reachable(row: &Value) -> bool {
    ["kb", "mo", "js"]
        .iter()
        .any(|k| row[k]["inputs"].as_array().is_some_and(|i| !i.is_empty()))
}
/// How one binding reads in a sentence: "JS3 Button 23", "F8".
fn spoken(short: &str, input: &Value) -> String {
    let text = input["text"].as_str().unwrap_or_default();
    match input["device"].as_str() {
        Some(device) if short == "js" || short == "gp" => {
            format!("{} {text}", device.to_ascii_uppercase())
        }
        _ => text.to_owned(),
    }
}
/// Give every row of one section its standing:
/// `bound`, or `via` when another row of the same control is bound, or `lost`
/// when the player cleared it and nothing else does its job, or `pad` when
/// only a gamepad has it, or `none`.
fn settle(rows: &mut [Value]) {
    let ids: HashSet<&str> = rows.iter().filter_map(|r| r["id"].as_str()).collect();
    let parts: Vec<(String, Role)> = rows
        .iter()
        .map(|r| family(r["id"].as_str().unwrap_or_default(), &ids))
        .collect();
    let mut families: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, (name, _)) in parts.iter().enumerate() {
        families.entry(name.as_str()).or_default().push(i);
    }
    let mut verdicts = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        if reachable(row) {
            verdicts.push(("bound", vec![]));
            continue;
        }
        let members = &families[parts[i].0.as_str()];
        let valued = members
            .iter()
            .any(|m| matches!(parts[*m].1, Role::Axis | Role::Plus | Role::Minus));
        let switched = members
            .iter()
            .any(|m| matches!(parts[*m].1, Role::Toggle | Role::On | Role::Off));
        // A plain row is the axis of its value rows and the toggle of its switches.
        let roles = |m: usize| -> Vec<Role> {
            match parts[m].1 {
                Role::Base => {
                    let mut out = vec![];
                    if valued {
                        out.push(Role::Axis);
                    }
                    if switched {
                        out.push(Role::Toggle);
                    }
                    out
                }
                role => vec![role],
            }
        };
        let others: Vec<(usize, Vec<Role>)> = members
            .iter()
            .filter(|m| **m != i && reachable(&rows[**m]))
            .map(|m| (*m, roles(*m)))
            .collect();
        let have = |role: Role| others.iter().any(|(_, r)| r.contains(&role));
        let mut by: Vec<Role> = vec![];
        for role in roles(i) {
            let found: &[Role] = match role {
                Role::Plus if have(Role::Axis) => &[Role::Axis],
                Role::Plus if have(Role::Plus) => &[Role::Plus],
                Role::Minus if have(Role::Axis) => &[Role::Axis],
                Role::Minus if have(Role::Minus) => &[Role::Minus],
                Role::Axis if have(Role::Axis) => &[Role::Axis],
                Role::Axis if have(Role::Plus) && have(Role::Minus) => &[Role::Plus, Role::Minus],
                Role::Toggle if have(Role::Toggle) => &[Role::Toggle],
                Role::Toggle if have(Role::On) && have(Role::Off) => &[Role::On, Role::Off],
                Role::On if have(Role::Toggle) => &[Role::Toggle],
                Role::On if have(Role::On) => &[Role::On],
                Role::Off if have(Role::Toggle) => &[Role::Toggle],
                Role::Off if have(Role::Off) => &[Role::Off],
                _ => &[],
            };
            by.extend(found);
        }
        let via: Vec<Value> = others
            .iter()
            .filter(|(_, r)| r.iter().any(|role| by.contains(role)))
            .take(3)
            .map(|(m, _)| {
                let other = &rows[*m];
                let keys: Vec<String> = KINDS
                    .iter()
                    .filter(|(_, _, short)| *short != "gp")
                    .flat_map(|(_, _, short)| {
                        other[*short]["inputs"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|i| spoken(short, i))
                    })
                    .collect();
                json!({"id":other["id"],"label":other["label"],"text":keys.join(", ")})
            })
            .collect();
        let cleared = ["kb", "mo", "js"].iter().any(|k| row[k]["from"] == "cleared");
        let pad = row["gp"]["inputs"].as_array().is_some_and(|i| !i.is_empty());
        verdicts.push(match () {
            _ if !via.is_empty() => ("via", via),
            _ if cleared => ("lost", vec![]),
            _ if pad => ("pad", vec![]),
            _ => ("none", vec![]),
        });
    }
    for (row, (status, via)) in rows.iter_mut().zip(verdicts) {
        row["status"] = json!(status);
        row["unbound"] = json!(matches!(status, "none" | "lost"));
        if !via.is_empty() {
            row["via"] = json!(via);
        }
    }
}
/// Sort key that puts "button9" before "button10".
fn natural(input: &str) -> (String, u32) {
    let digits = input.len() - input.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (name, number) = input.split_at(input.len() - digits);
    (name.to_owned(), number.parse().unwrap_or(0))
}
/// Every stick turned around: for each physical control, the actions on it.
/// The layout of a known stick comes from `sticks.json`. The actions always
/// come from the rows above, so a rebind in the game shows up here too.
fn reference(groups: &[Value], devices: &[Value]) -> Value {
    let mut uses: HashMap<(String, String), Vec<Value>> = HashMap::new();
    let mut bound_maps: HashSet<String> = HashSet::new();
    for group in groups {
        for action in group["actions"].as_array().into_iter().flatten() {
            for input in action["js"]["inputs"].as_array().into_iter().flatten() {
                let device = input["device"].as_str().unwrap_or("js1");
                let whole = input["input"].as_str().unwrap_or_default();
                let (mods, key) = whole.rsplit_once('+').unwrap_or(("", whole));
                let with = mods
                    .split('+')
                    .filter(|m| !m.is_empty())
                    .map(|m| part_name(Kind::Joystick, m.trim()))
                    .collect::<Vec<_>>()
                    .join(" + ");
                bound_maps.insert(group["id"].as_str().unwrap_or_default().to_owned());
                uses.entry((device.to_owned(), key.trim().to_owned()))
                    .or_default()
                    .push(json!({
                        "map": group["id"], "group": group["label"],
                        "id": action["id"], "label": action["label"], "press": action["mode"],
                        "mods": mods, "with": with, "from": action["js"]["from"],
                    }));
            }
        }
    }
    let sticks = &STICKS["sticks"];
    let mut noted: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for device in devices.iter().filter(|d| d["kind"] == "js") {
        let id = device["id"].as_str().unwrap_or_default();
        let layout = &sticks[device["hid"].as_str().unwrap_or_default()];
        let mut take = |input: &str| uses.remove(&(id.to_owned(), input.to_owned())).unwrap_or_default();
        let mut count = 0;
        let mut clusters = Vec::new();
        for cluster in layout["clusters"].as_array().into_iter().flatten() {
            let name = cluster["id"].as_str().unwrap_or_default();
            let mut controls = Vec::new();
            let mut add = |key: &str, label: &str, input: &str| {
                let found = take(input);
                count += found.len();
                let spot = format!("{name}.{key}");
                let mut notes = serde_json::Map::new();
                for (kind, texts) in layout.as_object().into_iter().flatten() {
                    if let Some(text) = texts[&spot].as_str() {
                        notes.insert(kind.clone(), json!(text));
                    }
                }
                controls.push(json!({
                    "key": key, "name": label, "input": input,
                    "text": text(Kind::Joystick, input), "uses": found, "notes": notes,
                }));
            };
            if let Some(hat) = cluster["hat"].as_object() {
                for (key, label) in [
                    ("up", "Up"),
                    ("right", "Right"),
                    ("down", "Down"),
                    ("left", "Left"),
                    ("press", "Press"),
                ] {
                    if let Some(input) = hat.get(key).and_then(Value::as_str) {
                        add(key, label, input);
                    }
                }
            }
            for pair in cluster["buttons"].as_array().into_iter().flatten() {
                if let (Some(label), Some(input)) = (pair[0].as_str(), pair[1].as_str()) {
                    add(input, label, input);
                }
            }
            clusters.push(json!({
                "id": name, "name": cluster["name"], "title": cluster["title"],
                "kind": if cluster["hat"].is_object() { "hat" } else { "buttons" },
                "controls": controls,
            }));
        }
        for (kind, texts) in layout.as_object().into_iter().flatten() {
            if texts.as_object().is_some_and(|t| t.values().all(Value::is_string)) {
                noted.insert(kind);
            }
        }
        // Whatever the layout does not name still shows, so nothing is hidden.
        let mut other: Vec<(String, Vec<Value>)> = uses
            .iter()
            .filter(|((d, _), _)| d == id)
            .map(|((_, input), list)| (input.clone(), list.clone()))
            .collect();
        other.sort_by_key(|(input, _)| natural(input));
        uses.retain(|(d, _), _| d != id);
        count += other.iter().map(|(_, l)| l.len()).sum::<usize>();
        let other: Vec<Value> = other
            .into_iter()
            .map(|(input, list)| json!({"input":input,"text":text(Kind::Joystick,&input),"uses":list}))
            .collect();
        out.push(json!({
            "id": id, "name": device["name"], "hid": device["hid"],
            "title": layout["title"].as_str().unwrap_or(device["name"].as_str().unwrap_or(id)),
            "grip": layout["grip"], "hand": layout["hand"],
            "drawn": layout.is_object(), "clusters": clusters, "other": other, "count": count,
        }));
    }
    // Stock bindings of a stick number the player's file does not list.
    let mut stray: Vec<_> = uses.into_iter().collect();
    stray.sort_by(|a, b| a.0.cmp(&b.0));
    let mut ghosts: Vec<Value> = Vec::new();
    for ((device, input), list) in stray {
        let item = json!({"input":input,"text":text(Kind::Joystick,&input),"uses":list});
        match ghosts.iter_mut().find(|g| g["id"] == device.as_str()) {
            Some(ghost) => {
                ghost["count"] = json!(ghost["count"].as_u64().unwrap_or(0) + list_len(&item));
                ghost["other"].as_array_mut().unwrap().push(item);
            }
            None => ghosts.push(json!({
                "id": device, "name": "Not in your saved bindings", "hid": null,
                "title": device.to_ascii_uppercase(), "grip": null, "hand": null,
                "drawn": false, "clusters": [], "count": list_len(&item), "other": [item],
            })),
        }
    }
    out.extend(ghosts);
    let all = STICKS["modes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let maps_of = |mode: &Value| -> Vec<Value> { mode["maps"].as_array().cloned().unwrap_or_default() };
    let modes: Vec<Value> = all
        .iter()
        .filter(|mode| {
            mode["notes"].as_str().is_some_and(|n| noted.contains(n))
                || maps_of(mode)
                    .iter()
                    .any(|m| m.as_str().is_some_and(|m| bound_maps.contains(m)))
        })
        .map(|mode| {
            let under = all
                .iter()
                .find(|m| m["id"] == mode["under"] && mode["under"].is_string())
                .map(maps_of)
                .unwrap_or_default();
            json!({"id":mode["id"],"label":mode["label"],"maps":maps_of(mode),"under":under,"notes":mode["notes"]})
        })
        .collect();
    json!({"modes":modes,"sticks":out})
}
fn list_len(item: &Value) -> u64 {
    item["uses"].as_array().map_or(0, |l| l.len() as u64)
}
fn named(labels: &HashMap<String, String>, raw: &str, id: &str) -> String {
    raw.strip_prefix('@')
        .and_then(|key| labels.get(&key.to_ascii_lowercase()))
        .cloned()
        .unwrap_or_else(|| readable(id))
}
/// The lines of one action as a person reads them: "JS3 Button 23", "KB1 cleared".
fn lines_text(lines: Option<&Vec<Rebind>>) -> String {
    let Some(lines) = lines.filter(|l| !l.is_empty()) else {
        return "Game default".to_owned();
    };
    lines
        .iter()
        .map(|r| {
            let short = KINDS.iter().find(|(k, _, _)| *k == r.kind).unwrap().2;
            let tag = format!("{}{}", short.to_ascii_uppercase(), r.device);
            if r.input.is_empty() {
                format!("{tag} cleared")
            } else if short == "kb" && r.device == 1 {
                text(r.kind, &r.input)
            } else {
                format!("{tag} {}", text(r.kind, &r.input))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
/// Curves, dead zones and which stick has which number, from one saved file.
fn settings(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut inside: Option<String> = None;
    for tag in tags(text) {
        match (tag.name, tag.close) {
            ("options", false) => {
                let short = KINDS
                    .iter()
                    .find(|(_, n, _)| Some(*n) == tag.get("type"))
                    .map_or("", |k| k.2);
                let name = format!(
                    "{}{}",
                    short.to_ascii_uppercase(),
                    tag.get("instance").unwrap_or_default()
                );
                if let Some(product) = tag.get("Product") {
                    let product = product.split('{').next().unwrap_or(product).trim();
                    out.insert(format!("{name} device"), product.to_owned());
                }
                inside = (!tag.empty).then_some(name);
            }
            ("deviceoptions", false) => {
                let name = tag.get("name").unwrap_or_default();
                let name = name.split('{').next().unwrap_or(name).trim().to_owned();
                inside = (!tag.empty).then_some(name);
            }
            ("options" | "deviceoptions", true) => inside = None,
            (name, false) => {
                if let Some(owner) = &inside {
                    let input = tag.get("input").map(|i| format!(" {i}")).unwrap_or_default();
                    let value: Vec<String> = tag
                        .attrs
                        .iter()
                        .filter(|(k, _)| !k.eq_ignore_ascii_case("input"))
                        .map(|(k, v)| format!("{k} {v}"))
                        .collect();
                    out.insert(
                        format!("{owner} {}{input}", readable(name).to_ascii_lowercase()),
                        value.join(", "),
                    );
                }
            }
            _ => {}
        }
    }
    out
}
impl Book {
    /// What differs between two saved binding files, in the view's words.
    /// Works for the game's own file and for a layout exported from the game.
    pub fn compare(&self, old: &str, new: &str) -> Vec<Value> {
        let (maps, _, labels) = self.view();
        let (before, after) = (overrides(old), overrides(new));
        let mut keys: Vec<&String> = before.rebinds.keys().chain(after.rebinds.keys()).collect();
        keys.sort();
        keys.dedup();
        let same = |a: Option<&Vec<Rebind>>, b: Option<&Vec<Rebind>>| {
            let set = |l: Option<&Vec<Rebind>>| {
                let mut all: Vec<_> = l
                    .into_iter()
                    .flatten()
                    .map(|r| (KINDS.iter().position(|k| k.0 == r.kind), r.device, r.input.clone()))
                    .collect();
                all.sort();
                all
            };
            set(a) == set(b)
        };
        let mut out = Vec::new();
        for key in keys {
            let (was, now) = (before.rebinds.get(key), after.rebinds.get(key));
            if same(was, now) {
                continue;
            }
            let (map, action) = key.split_once('/').unwrap_or(("", key));
            let group = maps.iter().find(|m| m.id == map);
            let row = group.and_then(|m| m.actions.iter().find(|a| a.id == action));
            out.push(json!({
                "where": group.map_or_else(|| readable(map), |m| named(&labels, &m.label, &m.id)),
                "name": row.map_or_else(|| readable(action), |a| named(&labels, &a.label, &a.id)),
                "was": lines_text(was), "now": lines_text(now),
            }));
        }
        let (before, after) = (settings(old), settings(new));
        let mut keys: Vec<&String> = before.keys().chain(after.keys()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let (was, now) = (before.get(key), after.get(key));
            if was != now {
                out.push(json!({
                    "where": "Stick settings", "name": key,
                    "was": was.map_or("Not set", String::as_str),
                    "now": now.map_or("Not set", String::as_str),
                }));
            }
        }
        out
    }
    /// What a new build of the game changed in its own default bindings.
    pub fn patch(&self, old: &str, new: &str) -> Value {
        let (_, _, labels) = self.view();
        let flat = |source: &str| -> Vec<(String, String, String, String)> {
            defaults(source)
                .iter()
                .flat_map(|m| {
                    let group = named(&labels, &m.label, &m.id);
                    m.actions
                        .iter()
                        .filter(|a| !a.label.is_empty())
                        .map(|a| {
                            let keys: Vec<String> = KINDS
                                .iter()
                                .enumerate()
                                .filter(|(slot, _)| !a.inputs[*slot].is_empty())
                                .map(|(slot, (kind, name, _))| {
                                    let list: Vec<String> =
                                        a.inputs[slot].iter().map(|i| text(*kind, i)).collect();
                                    format!("{name} {}", list.join(" or "))
                                })
                                .collect();
                            let shown = if keys.is_empty() { "Nothing".to_owned() } else { keys.join(", ") };
                            (format!("{}/{}", m.id, a.id), group.clone(), named(&labels, &a.label, &a.id), shown)
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let (before, after) = (flat(old), flat(new));
        let find = |list: &[(String, String, String, String)], key: &str| {
            list.iter().position(|row| row.0 == key)
        };
        let line = |row: &(String, String, String, String)| json!({"where":row.1,"name":row.2,"now":row.3});
        let added: Vec<Value> = after.iter().filter(|r| find(&before, &r.0).is_none()).map(line).collect();
        let removed: Vec<Value> = before.iter().filter(|r| find(&after, &r.0).is_none()).map(line).collect();
        let changed: Vec<Value> = after
            .iter()
            .filter_map(|r| {
                let old = &before[find(&before, &r.0)?];
                (old.3 != r.3).then(|| json!({"where":r.1,"name":r.2,"was":old.3,"now":r.3}))
            })
            .collect();
        json!({"added":added,"removed":removed,"changed":changed})
    }
}
/// The settings of the game's own options file, by name.
pub fn attributes(text: &str) -> std::collections::BTreeMap<String, String> {
    tags(text)
        .filter(|t| t.name == "Attr" && !t.close)
        .filter_map(|t| Some((t.get("name")?.to_owned(), t.get("value")?.to_owned())))
        .collect()
}
/// The name a saved layout gave itself.
pub fn profile_name(text: &str) -> Option<String> {
    tags(text)
        .take(4)
        .find_map(|t| t.get("profileName").map(str::to_owned))
        .filter(|n| !n.is_empty())
}
/// Whether this reads as a file of bindings at all.
pub fn is_bindings(text: &str) -> bool {
    tags(text).take(3).any(|t| t.name == "ActionMaps")
}
/// "v_shield_raise_level_forward" reads as "Shield raise level forward" when
/// the game's own label is not on this PC.
pub fn readable(id: &str) -> String {
    let text = id
        .strip_prefix("v_")
        .or_else(|| id.strip_prefix("pc_"))
        .unwrap_or(id)
        .replace('_', " ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => text,
    }
}
/// The entries of the game's English text file that the profile refers to.
fn labels(text: &str, wanted: &HashSet<String>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim_start_matches('\u{feff}').trim();
        let key = key.split(',').next().unwrap_or(key).to_ascii_lowercase();
        let value = value.trim().replace("\\n", " ");
        let value = value.as_str();
        if wanted.contains(&key)
            && !value.is_empty()
            && value.len() <= 120
            && !value.starts_with('@')
            && !value.chars().any(char::is_control)
        {
            out.insert(key, value.to_owned());
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub const DEFAULTS: &str = "examples/bindings/defaultProfile.xml";
    pub const PROFILE: &str = "examples/bindings/actionmaps.xml";
    #[test]
    fn scanner() {
        let text = "<?xml version=\"1.0\"?><!-- <skip a=\"1\"> --><a x=\"1 &amp; 2\" y='z'><b/></a>";
        let seen: Vec<_> = tags(text)
            .map(|t| (t.name.to_owned(), t.close, t.empty, t.attrs.len()))
            .collect();
        assert_eq!(
            seen,
            [
                ("a".to_owned(), false, false, 2),
                ("b".to_owned(), false, true, 0),
                ("a".to_owned(), true, false, 0)
            ]
        );
        assert_eq!(tags(text).next().unwrap().get("x"), Some("1 & 2"));
        // A cut-off file ends the scan instead of inventing a tag.
        assert_eq!(tags("<a x=\"1").count(), 0);
    }
    #[test]
    fn default_profile() {
        let maps = defaults(&fs::read_to_string(DEFAULTS).unwrap());
        let power = maps.iter().find(|m| m.id == "spaceship_power").unwrap();
        let find = |id: &str| power.actions.iter().find(|a| a.id == id).unwrap();
        let up = find("v_engineering_assignment_engine_increase");
        assert_eq!(up.inputs[0], ["f6"]);
        assert_eq!(up.mode, "tap");
        assert_eq!(find("v_engineering_assignment_engine_max").mode, "hold");
        // The action group at the top of the profile is not an action map.
        assert!(maps.iter().all(|m| m.actions.iter().all(|a| a.id != "v_attack_all")));
        let ui = maps.iter().find(|m| m.id == "default").unwrap();
        assert_eq!(ui.actions[0].inputs[0], ["enter", "np_enter"]);
        assert_eq!(ui.actions[1].inputs[0], ["q"]);
        assert_eq!(ui.actions[1].mode, "double_tap");
    }
    #[test]
    fn player_overrides() {
        let book = Book::files(Some(PROFILE.into()), Some(DEFAULTS.into()));
        let key = |map: &str, id: &str| book.keyboard(map, id);
        // Untouched: the game's default stands.
        assert_eq!(
            key("spaceship_power", "v_engineering_assignment_weapons_increase"),
            Some(Bound::Game(vec!["f5".into()]))
        );
        // A stick binding leaves the keyboard default alone.
        assert_eq!(
            key("spaceship_power", "v_engineering_assignment_reset"),
            Some(Bound::Game(vec!["f8".into()]))
        );
        assert_eq!(
            key("spaceship_defensive", "v_shield_raise_level_forward"),
            Some(Bound::Yours(vec![(1, "np_8".into())], false))
        );
        assert_eq!(
            key("spaceship_defensive", "v_shield_raise_level_back"),
            Some(Bound::None)
        );
        assert_eq!(
            key("spaceship_power", "v_power_toggle"),
            Some(Bound::Cleared)
        );
        assert_eq!(
            key("spaceship_defensive", "v_shield_reset_level"),
            Some(Bound::Yours(vec![(1, "ralt+np_5".into())], true))
        );
        assert_eq!(key("spaceship_power", "v_not_a_thing"), None);
        let view = book.snapshot();
        assert_eq!(view["profile"], true);
        assert_eq!(view["defaults"], true);
        assert_eq!(view["devices"][1]["id"], "js2");
        assert_eq!(view["devices"][1]["name"], "VKBsim Gladiator EVO OT L");
        assert_eq!(view["devices"][1]["hid"], "231d:3201");
        assert_eq!(hid("Keyboard {6F1D2B61-D5A0-11CF-BFC7-444553540000}"), None);
        let rows: Vec<&Value> = view["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["actions"].as_array().unwrap())
            .collect();
        let row = |id: &str| *rows.iter().find(|r| r["id"] == id).unwrap();
        let reset = row("v_engineering_assignment_reset");
        assert_eq!(reset["kb"]["from"], "game");
        assert_eq!(reset["js"]["inputs"][0]["device"], "js3");
        assert_eq!(reset["js"]["inputs"][0]["input"], "hat1_down");
        assert_eq!(reset["js"]["inputs"][0]["text"], "Hat 1 down");
        for (kind, input, shown) in [
            (Kind::Joystick, "lshift+button14", "Left Shift + Button 14"),
            (Kind::Joystick, "hat1_up", "Hat 1 up"),
            (Kind::Joystick, "rotz", "Rot Z axis"),
            (Kind::Joystick, "y", "Y axis"),
            (Kind::Joystick, "slider1", "Slider 1"),
            (Kind::Joystick, "button0", "button0"),
            (Kind::Keyboard, "f6+lalt", "Left Alt + F6"),
            (Kind::Keyboard, "scrolllock", "Scroll Lock"),
            (Kind::Keyboard, "mouse3", "Mouse 3"),
            (Kind::Keyboard, "lalt+mwheel_up", "Left Alt + Wheel up"),
            (Kind::Keyboard, "y", "Y"),
            (Kind::Mouse, "maxis_x", "Mouse X"),
            (Kind::Mouse, "mouse1", "Mouse 1"),
            (Kind::Gamepad, "shoulderl+y", "Left bumper + Y"),
            (Kind::Gamepad, "thumbrx", "Right stick X"),
            (Kind::Gamepad, "thumbl", "Left stick click"),
            (Kind::Gamepad, "thumbl_down", "Left stick down"),
            (Kind::Gamepad, "triggerr_btn", "Right trigger"),
            (Kind::Gamepad, "dpad_right", "D-pad right"),
            (Kind::Gamepad, "kb_lalt+back", "Left Alt + Back"),
            (Kind::Gamepad, "triggerl_r_btn", "triggerl r btn"),
            (Kind::Joystick, "HMD_Pitch", "HMD Pitch"),
        ] {
            assert_eq!(text(kind, input), shown, "{input}");
        }
        assert_eq!(reset["kb"]["inputs"][0]["text"], "F8");
        assert_eq!(reset["unbound"], false);
        assert_eq!(row("v_shield_raise_level_back")["unbound"], true);
        assert_eq!(row("v_power_toggle")["kb"]["from"], "cleared");
        assert_eq!(row("v_power_toggle")["unbound"], true);
        // Unlabelled actions stay out, as in the game's own menu.
        assert!(rows.iter().all(|r| r["id"] != "v_hidden_debug"));
        // A binding the default profile does not list is still shown.
        assert_eq!(row("v_new_in_patch")["js"]["from"], "you");
        assert_eq!(row("v_new_in_patch")["label"], "New in patch");
    }
    #[test]
    fn one_control_several_rows() {
        let ids: HashSet<&str> = [
            "v_pitch", "v_pitch_up", "v_strafe_up", "v_strafe_vertical", "v_mining_throttle",
            "v_increase_mining_throttle", "v_ifcs_speed_limiter_up", "v_ifcs_speed_limiter_abs",
            "v_mfd_movement_up_short", "v_lights", "v_lights_on", "v_power_set_shields_off",
            "v_power_toggle_shields", "v_toggle_landing_system", "v_retract_landing_system",
            "v_view_dynamic_zoom_abs_toggle", "v_view_zoom_in", "v_new_in_patch",
        ]
        .into();
        let part = |id: &str| family(id, &ids);
        assert_eq!(part("v_pitch_up"), ("v_pitch".into(), Role::Plus));
        assert_eq!(part("v_strafe_up"), ("v_strafe_vertical".into(), Role::Plus));
        assert_eq!(part("v_increase_mining_throttle"), ("v_mining_throttle".into(), Role::Plus));
        assert_eq!(part("v_mining_throttle"), ("v_mining_throttle".into(), Role::Base));
        assert_eq!(part("v_ifcs_speed_limiter_up"), ("v_ifcs_speed_limiter".into(), Role::Plus));
        assert_eq!(part("v_ifcs_speed_limiter_abs"), ("v_ifcs_speed_limiter".into(), Role::Axis));
        assert_eq!(part("v_lights_on"), ("v_lights".into(), Role::On));
        assert_eq!(part("v_power_set_shields_off"), ("v_power_shields".into(), Role::Off));
        assert_eq!(part("v_power_toggle_shields"), ("v_power_shields".into(), Role::Toggle));
        assert_eq!(part("v_retract_landing_system"), ("v_landing_system".into(), Role::Off));
        assert_eq!(part("v_view_zoom_in"), ("v_view_zoom".into(), Role::Plus));
        // Moving a cursor up is not a setting going up, and a switch of an
        // axis mode is neither the axis nor a plain switch.
        for alone in ["v_mfd_movement_up_short", "v_view_dynamic_zoom_abs_toggle", "v_new_in_patch"] {
            assert_eq!(part(alone), (alone.into(), Role::Base));
        }
        let book = Book::files(Some(PROFILE.into()), Some(DEFAULTS.into()));
        let view = book.snapshot();
        let rows: Vec<&Value> = view["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["actions"].as_array().unwrap())
            .collect();
        let row = |id: &str| *rows.iter().find(|r| r["id"] == id).unwrap();
        // The axis is empty, and the two buttons do its job.
        let axis = row("v_mining_throttle");
        assert_eq!(axis["status"], "via");
        assert_eq!(axis["unbound"], false);
        assert_eq!(axis["via"][0]["label"], "Increase mining throttle");
        assert_eq!(axis["via"][0]["text"], "Mouse wheel, JS2 Button 23");
        assert_eq!(axis["via"][1]["text"], "JS2 Button 24");
        assert_eq!(row("v_increase_mining_throttle")["status"], "bound");
        // Cleared with nothing in its place, and never bound at all.
        assert_eq!(row("v_power_toggle")["status"], "lost");
        assert_eq!(row("v_shield_raise_level_back")["status"], "none");
        // One of a pair alone does not cover the other.
        assert_eq!(row("v_engineering_assignment_engine_max")["status"], "bound");
        // The game's stock stick layout is on stick 1.
        assert_eq!(row("v_toggle_mining_laser_fire")["js"]["inputs"][0]["device"], "js1");
        assert_eq!(row("v_toggle_mining_laser_fire")["js"]["from"], "game");
    }
    #[test]
    fn sticks_turned_around() {
        let book = Book::files(Some(PROFILE.into()), Some(DEFAULTS.into()));
        let view = book.snapshot();
        let reference = &view["reference"];
        let modes: Vec<&str> = reference["modes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap())
            .collect();
        // The public copy has no notes on what the owner's sticks and camera
        // helper do by themselves, and so no Camera tab.
        let notes = cfg!(feature = "owner");
        assert_eq!(modes, if notes { &["flight", "mining", "foot", "camera"][..] } else { &["flight", "mining", "foot"] });
        assert_eq!(reference["modes"][1]["under"][0], "seat_general");
        let stick = |id: &str| {
            reference["sticks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == id)
                .unwrap()
        };
        let control = |stick: &Value, cluster: &str, key: &str| -> Value {
            stick["clusters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == cluster)
                .unwrap()["controls"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["key"] == key)
                .unwrap()
                .clone()
        };
        // The sample numbers the left stick 2 and the right stick 3.
        let (left, right) = (stick("js2"), stick("js3"));
        assert_eq!(left["title"], "Left stick");
        assert_eq!(left["drawn"], true);
        let away = control(left, "en1", "button23");
        assert_eq!(away["name"], "Away");
        assert_eq!(away["uses"][0]["id"], "v_increase_mining_throttle");
        assert_eq!(away["uses"][0]["map"], "spaceship_mining");
        // A binding with Left Shift held sits on the same control.
        let press = control(left, "a4", "press");
        assert_eq!(press["input"], "button14");
        assert_eq!(press["uses"][0]["mods"], "lshift");
        assert_eq!(press["uses"][0]["with"], "Left Shift");
        if notes {
            assert_eq!(control(left, "rapid", "button21")["notes"]["fixed"], "Shift: hold for the amber layer");
            assert_eq!(control(right, "a3", "up")["notes"]["camera"], "Camera forward");
        }
        assert_eq!(left["count"], 4);
        assert_eq!(right["title"], "Right stick");
        assert_eq!(control(right, "a1", "down")["uses"][0]["id"], "v_engineering_assignment_reset");
        // An input the layout does not name is still listed.
        assert_eq!(right["other"][0]["text"], "Hat 2 up");
        assert_eq!(right["other"][0]["uses"][0]["id"], "v_shield_raise_level_forward");
        // The game's stock bindings sit on a stick 1 the player's file lacks.
        let stock = stick("js1");
        assert_eq!(stock["drawn"], false);
        let inputs: Vec<&str> = stock["other"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["input"].as_str().unwrap())
            .collect();
        assert_eq!(inputs, ["button1", "button2"]);
        assert_eq!(stock["count"], 2);
    }
    #[test]
    fn two_files_compared() {
        let book = Book::files(Some(PROFILE.into()), Some(DEFAULTS.into()));
        // A checkout may hold the sample with either line ending.
        let old = fs::read_to_string(PROFILE).unwrap().replace("\r\n", "\n");
        assert_eq!(book.compare(&old, &old), Vec::<Value>::new());
        let new = old
            .replace("js2_button23", "js2_lshift+button23")
            .replace("<flight_move_roll invert=\"1\"/>", "<flight_move_roll invert=\"0\" exponent=\"1.5\"/>")
            .replace("   <action name=\"v_new_in_patch\">\n    <rebind input=\"js2_button5\"/>\n   </action>\n", "")
            .replace("instance=\"3\" Product=\"VKBsim Gladiator EVO R ", "instance=\"3\" Product=\"Another stick ");
        let lines = book.compare(&old.replace("\r\n", "\n"), &new.replace("\r\n", "\n"));
        let line = |name: &str| lines.iter().find(|l| l["name"] == name).unwrap_or(&Value::Null);
        assert_eq!(line("Increase mining throttle")["where"], "Spaceship mining");
        assert_eq!(line("Increase mining throttle")["was"], "JS2 Button 23");
        assert_eq!(line("Increase mining throttle")["now"], "JS2 Left Shift + Button 23");
        assert_eq!(line("New in patch")["now"], "Game default");
        assert_eq!(line("JS2 flight move roll")["was"], "invert 1");
        assert_eq!(line("JS2 flight move roll")["now"], "invert 0, exponent 1.5");
        assert_eq!(line("JS3 device")["now"], "Another stick");
        assert_eq!(lines.len(), 4);
        assert!(is_bindings(&old) && !is_bindings("<Act"));
        assert_eq!(profile_name(&old).as_deref(), Some("default"));
    }
    #[test]
    fn without_the_default_profile() {
        let book = Book::files(Some(PROFILE.into()), None);
        assert_eq!(
            book.keyboard("spaceship_power", "v_engineering_assignment_weapons_increase"),
            None
        );
        assert_eq!(
            book.keyboard("spaceship_defensive", "v_shield_raise_level_forward"),
            Some(Bound::Yours(vec![(1, "np_8".into())], false))
        );
        let view = book.snapshot();
        assert_eq!(view["defaults"], false);
        assert!(!view["groups"].as_array().unwrap().is_empty());
    }
    #[tokio::test]
    #[ignore = "Requires the player's own game install. Run from the project root"]
    async fn local_game_files() {
        println!("default profile: {:?}", crate::profile::refresh().await);
        let book = Book::live("../StarCitizen/LIVE/build_manifest.id", None);
        let view = book.snapshot();
        assert_eq!(view["profile"], true);
        assert_eq!(view["defaults"], true);
        let rows: Vec<&Value> = view["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["actions"].as_array().unwrap())
            .collect();
        let unbound = rows.iter().filter(|r| r["unbound"] == true).count();
        println!("{} actions, {unbound} unbound", rows.len());
        println!("devices: {}", view["devices"]);
        for group in view["groups"].as_array().unwrap().iter().take(6) {
            println!("{} | {}", group["label"], group["actions"][0]["label"]);
        }
        assert!(rows.len() > 500);
        let bridge = crate::bridge::Bridge::simulated(book);
        for row in bridge.status()["controls"].as_array().unwrap() {
            println!("{} | {} | {}", row["label"], row["keys"], row["reason"]);
        }
    }
}
