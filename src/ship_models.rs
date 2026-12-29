//! Class names and model filenames, never display names or client paths.
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn valid(key: &str) -> bool {
    key.len() <= 100
        && key.contains('_')
        && key
            .split('_')
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn parts(id: &str) -> Option<(String, Vec<&str>)> {
    if !valid(id) {
        return None;
    }
    let mut fields = id.split('_');
    let maker = fields.next()?;
    let series = fields.next()?;
    let mut tags: Vec<_> = fields.collect();
    // Series whose class codes vary within a family, and multi-word hull names.
    let family = match (maker, series) {
        ("crus", "a1" | "c1" | "e1") if tags.first() == Some(&"spirit") => {
            tags[0] = series;
            "crus_spirit".into()
        }
        ("anvl", "c8" | "c8x" | "c8r") if tags.first() == Some(&"pisces") => {
            tags[0] = series;
            "anvl_pisces".into()
        }
        ("orig", "100i" | "125a" | "135c") => {
            tags.insert(0, series);
            "orig_100".into()
        }
        ("orig", "300i" | "315p" | "325a" | "350r") => {
            tags.insert(0, series);
            "orig_300".into()
        }
        ("orig", "g12" | "g12a" | "g12r") => {
            tags.insert(0, series);
            "orig_g12".into()
        }
        ("xian", "railen") => "gama_railen".into(),
        ("espr", "blade" | "glaive" | "stinger") => format!("vncl_{series}"),
        ("crus", "star") | ("drak", "command") => {
            if tags.is_empty() {
                return None;
            }
            format!("{maker}_{series}_{}", tags.remove(0))
        }
        _ => format!("{maker}_{series}"),
    };
    Some((family, tags))
}

fn generation<'a>(tags: &[&'a str]) -> &'a str {
    tags.iter()
        .copied()
        .find(|s| {
            s.strip_prefix("mk")
                .is_some_and(|n| n.parse::<u8>().is_ok())
        })
        .unwrap_or("mk1")
}
fn rank(key: &str, candidate: &str) -> Option<i32> {
    let (family, want) = parts(key)?;
    let (other, have) = parts(candidate)?;
    if family != other {
        return None;
    }
    if key == candidate {
        return Some(100000);
    }
    if want == have {
        return Some(90000);
    }
    let mut score = 0;
    if generation(&want) == generation(&have) {
        score += 120
    }
    if want.starts_with(&have) {
        score += 60
    }
    for (index, tag) in have.iter().enumerate() {
        if tag.starts_with("mk") {
            continue;
        }
        if want.contains(tag) {
            score += if index == 0 { 100 } else { 40 };
        } else if index == 0
            && family == "anvl_hornet"
            && want
                .first()
                .is_some_and(|s| s.starts_with("f7c") && tag.starts_with("f7c"))
        {
            score += 45
        } else {
            score -= 10
        }
    }
    if family == "misc_hull"
        && let (Some(a), Some(b)) = (want.first(), have.first())
        && a.len() == 1
        && b.len() == 1
    {
        score -= i32::from(a.as_bytes()[0].abs_diff(b.as_bytes()[0])) * 10;
    }
    // Stable defaults when no available variant shares additional tokens.
    if matches!(
        candidate,
        "drak_cutlass_black"
            | "rsi_constellation_andromeda"
            | "anvl_c8_pisces"
            | "orig_100i"
            | "orig_300i"
            | "anvl_hornet_f7c"
            | "rsi_ursa_rover"
            | "misc_starlancer_max"
    ) {
        score += 4
    }
    Some(score)
}

pub fn is_base(class: &str, stem: &str) -> bool {
    class
        .to_ascii_lowercase()
        .strip_prefix(stem)
        .is_some_and(|tail| tail.starts_with('_'))
}
pub(crate) fn safe(dir: &Path, file: &Path) -> bool {
    fs::symlink_metadata(file).is_ok_and(|m| m.is_file() && m.len() <= 64 * 1024 * 1024)
        && file
            .canonicalize()
            .is_ok_and(|path| path.parent() == Some(dir))
}
pub fn resolve(dir: &Path, class: &str) -> Option<(PathBuf, bool)> {
    if !valid(class) {
        return None;
    }
    let key = class.to_ascii_lowercase();
    let exact = dir.join(format!("{key}.glb"));
    if safe(dir, &exact) {
        return Some((exact, false));
    }
    let mut choices = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("glb"))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|x| x.to_str()) else {
            continue;
        };
        let name = stem.to_ascii_lowercase();
        if let Some(score) = rank(&key, &name) {
            choices.push((-score, name, path))
        }
    }
    choices.sort();
    choices
        .into_iter()
        .find(|(_, _, p)| safe(dir, p))
        .map(|(_, name, p)| (p, name != key))
}

// Exact local models win. Otherwise compare the best candidate in each root.
pub fn select(roots: &[PathBuf], class: &str) -> Option<(PathBuf, bool)> {
    let key = class.to_ascii_lowercase();
    let mut best = None;
    for dir in roots {
        if let Some((file, fallback)) = resolve(dir, class) {
            if !fallback {
                return Some((file, false));
            }
            let name = file.file_stem()?.to_str()?.to_ascii_lowercase();
            let score = rank(&key, &name)?;
            if best.as_ref().is_none_or(|(prev, _)| score > *prev) {
                best = Some((score, file));
            }
        }
    }
    best.map(|(_, file)| (file, true))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn variants() {
        for (class, preferred, other) in [
            (
                "drak_cutlass_steel",
                "drak_cutlass_black",
                "drak_cutlass_red",
            ),
            (
                "anvl_hornet_f7cs_mk2",
                "anvl_hornet_f7cm_mk2",
                "anvl_hornet_f7c",
            ),
            (
                "anvl_hornet_f7c_mk2",
                "anvl_hornet_f7cm_mk2",
                "anvl_hornet_f7c",
            ),
            ("rsi_aurora_mr", "rsi_aurora_gs_cl", "rsi_aurora_mk2"),
            (
                "rsi_constellation_phoenix_emerald",
                "rsi_constellation_phoenix_gs",
                "rsi_constellation_andromeda",
            ),
            (
                "rsi_constellation_mk5_taurus",
                "rsi_constellation_mk5_centaurus",
                "rsi_constellation_taurus",
            ),
            ("misc_hull_e", "misc_hull_c", "misc_hull_a"),
            ("aegs_idris_p", "aegs_idris_p_fw_25", "aegs_idris_m"),
            (
                "drak_clipper_collector_military",
                "drak_clipper_collector",
                "drak_clipper",
            ),
            ("crus_c1_spirit", "crus_spirit_a1", "crus_starlifter_a2"),
            ("aegs_sabre_raven_ex", "aegs_sabre_raven", "aegs_sabre"),
            ("rsi_zeus_mr", "rsi_zeus_cl", "rsi_ursa_rover"),
            ("orig_315p", "orig_300i", "orig_125a"),
            (
                "anvl_c8r_pisces_rescue",
                "anvl_c8r_pisces",
                "anvl_c8_pisces",
            ),
        ] {
            assert!(rank(class, preferred) > rank(class, other), "{class}")
        }
        for (a, b) in [
            ("drak_cutter", "drak_cutlass_red"),
            ("crus_star_runner", "crus_star_lifter"),
            ("orig_400i", "orig_600i"),
            ("aegs_avengerx", "aegs_avenger_stalker"),
            ("anvl_arrow", "aegs_arrow"),
            ("misc_starlancer_tac", "misc_starlite"),
        ] {
            assert!(rank(a, b).is_none())
        }
    }
    #[test]
    #[ignore = "optional local catalog and models"]
    fn catalog() {
        let root = Path::new(
            fs::read_to_string(".local/ship-models.txt")
                .unwrap()
                .trim()
                .trim_start_matches('\u{feff}'),
        )
        .canonicalize()
        .unwrap();
        let names: std::collections::BTreeMap<String, String> = serde_json::from_slice(
            &fs::read(
                root.parent()
                    .unwrap()
                    .parent()
                    .unwrap()
                    .join("server/ship_names.json"),
            )
            .unwrap(),
        )
        .unwrap();
        let mut counts = [0; 4];
        for class in names.values() {
            let Some((file, fallback)) = resolve(&root, class) else {
                counts[3] += 1;
                eprintln!("unmatched {class}");
                continue;
            };
            let stem = file.file_stem().unwrap().to_str().unwrap();
            assert_eq!(parts(class).unwrap().0, parts(stem).unwrap().0);
            counts[if !fallback {
                0
            } else if is_base(class, stem) {
                1
            } else {
                2
            }] += 1;
        }
        eprintln!("exact / base / family / none {counts:?}");
    }
}
