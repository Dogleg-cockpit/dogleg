use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

type Slots = BTreeMap<String, String>;
const PORTS: [&str; 14] = [
    "Armor_Helmet",
    "Armor_Torso",
    "Armor_Arms",
    "Armor_Legs",
    "Armor_Undersuit",
    "backpack",
    "wep_sidearm",
    "wep_stocked_1",
    "wep_stocked_2",
    "wep_stocked_3",
    "weapon_attach_hand_right",
    "weapon_attach_hand_left",
    "utility_attach_1",
    "utility_attach_2",
];
/// One attachment row of the game log: (time stamp, player, class, item id, port).
pub(crate) fn attachment(line: &str) -> Option<(&str, &str, &str, &str, &str)> {
    let (prefix, row) = line.split_once("<AttachmentReceived> Player[")?;
    let (name, row) = row.split_once("] Attachment[")?;
    let (item, row) = row.split_once("] Status[persistent] Port[")?;
    let (port, _) = row.split_once(']')?;
    let (_, rest) = item.split_once(", ")?;
    let (class, id) = rest.split_once(", ")?;
    if class.is_empty()
        || class.len() > 96
        || !class
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || id.parse::<u64>().unwrap_or(0) == 0
    {
        return None;
    }
    let stamp = prefix
        .trim_start_matches('<')
        .split('>')
        .next()
        .unwrap_or("");
    Some((stamp, name, class, id, port))
}
fn parse(text: &str) -> Option<Value> {
    let mut player = None;
    let mut active = BTreeMap::new();
    let mut stamp = "";
    for line in text.lines() {
        let Some((at, name, class, id, port)) = attachment(line) else {
            continue;
        };
        if !PORTS.contains(&port) {
            continue;
        }
        if player.replace(name).is_some_and(|p| p != name) {
            return None;
        }
        active.retain(|_, &mut (_, old)| old != id);
        active.insert(port, (class, id));
        stamp = at;
    }
    if active.is_empty() {
        return None;
    }
    let slots: Slots = active
        .into_iter()
        .map(|(k, (v, _))| (k.to_owned(), v.to_owned()))
        .collect();
    Some(json!({"slots":slots,"at":stamp,"automatic":true}))
}
static LAST: Mutex<Option<(SystemTime, u64, Option<Value>, std::time::Instant)>> = Mutex::new(None);
pub fn current() -> Option<Value> {
    if !Path::new(".local/pilot-models.txt").is_file() {
        return None;
    }
    let mut file = fs::File::open(crate::game::log()).ok()?;
    let meta = file.metadata().ok()?;
    let modified = meta.modified().ok()?;
    let size = meta.len();
    let mut last = LAST.lock().ok()?;
    // The log grows all the time in play, and turning the suit asks for this
    // with every picture, so a reading also serves for two seconds.
    if let Some((t, n, data, at)) = &*last
        && (*t == modified && *n == size || at.elapsed().as_secs() < 2)
    {
        return data.clone();
    }
    let start = size.saturating_sub(8 * 1024 * 1024);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.take(size - start).read_to_end(&mut buf).ok()?;
    let result = parse(&String::from_utf8_lossy(&buf));
    *last = Some((modified, size, result.clone(), std::time::Instant::now()));
    result
}
pub fn folder() -> Option<PathBuf> {
    let path = fs::read_to_string(".local/pilot-models.txt").ok()?;
    Path::new(path.trim().trim_start_matches('\u{feff}'))
        .canonicalize()
        .ok()
}
pub fn file(root: &Path, part: &str) -> Option<PathBuf> {
    let p = root.join(part);
    let meta = p.symlink_metadata().ok()?;
    let path = p.canonicalize().ok()?;
    (meta.is_file() && meta.len() <= 32 * 1024 * 1024 && path.starts_with(root)).then_some(path)
}
fn find(root: &Path, port: &str, class: &str) -> Option<PathBuf> {
    let armor = port.starts_with("Armor_");
    let folder = if armor || port == "backpack" {
        "items"
    } else {
        "guns"
    };
    let prefix = if armor { "m_" } else { "" };
    let key = class.to_ascii_lowercase();
    let mut name = key.as_str();
    while name.contains('_') {
        if let Some(path) = file(root, &format!("{folder}/{prefix}{name}.glb")) {
            return Some(path);
        }
        let alias = match name {
            "cds_undersuit_01" => "m_cds_undersuit_armor_01",
            "cds_combat_heavy_arms_01" => "m_cds_heavy_armor_01_arms",
            "gmni_rifle_ballistic_01" => "brfl_fps_gmni_s71",
            "klwe_smg_energy_01" => "lsmg_fps_klwe_lumin",
            "grin_multitool_01" => "gdgt_fps_grin_multitool",
            "crlf_medgun_01" => "gdgt_fps_crlf_medical_gun",
            "grin_tractor_01" => "gdgt_fps_grin_tractor",
            "behr_rifle_ballistic_01" => "brfl_fps_behr_p4ar",
            "behr_smg_ballistic_01" => "bsmg_fps_behr_p8sc",
            "klwe_rifle_energy_01" => "lrfl_fps_klwe_gallant",
            "gmni_smg_ballistic_01" => "bsmg_fps_gmni_c54",
            "klwe_pistol_energy_01" => "lpst_fps_klwe_arclight",
            _ => "",
        };
        if !alias.is_empty() {
            return file(root, &format!("{folder}/{alias}.glb"));
        }
        name = name.rsplit_once('_')?.0;
    }
    None
}
pub fn models(data: &Value) -> Option<(PathBuf, BTreeMap<String, PathBuf>)> {
    let root = folder()?;
    let pilot = file(&root, "pilot.glb")?;
    let mut parts = BTreeMap::new();
    for (slot, value) in data["slots"].as_object()? {
        if let Some(path) = find(&root, slot, value.as_str()?) {
            parts.insert(slot.clone(), path);
        }
    }
    Some((pilot, parts))
}
#[test]
fn moves_and_replacements() {
    let row = |name: &str, id: u64, slot: &str| {
        format!(
            "<2026-01-01T00:00:01Z> <AttachmentReceived> Player[{name}] Attachment[item, rifle_{id}, {id}] Status[persistent] Port[{slot}]\n"
        )
    };
    let a = row("A", 1, "wep_stocked_2")
        + &row("A", 1, "weapon_attach_hand_right")
        + &row("A", 2, "weapon_attach_hand_right")
        + &row("A", 3, "other");
    assert_eq!(
        parse(&a).unwrap()["slots"],
        json!({"weapon_attach_hand_right":"rifle_2"})
    );
    assert!(parse(&(a + &row("B", 4, "wep_sidearm"))).is_none());
}
