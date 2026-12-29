//! A copy of the player's own records for each day, on this PC. Each file is
//! read and checked first, so a damaged one never replaces a good copy.
//! Encrypted files stay encrypted, so only this Windows account can read them.
//! Credentials, paired devices and flight recordings are left out.
use crate::{App, control::Access, devices::protect, earnings};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

/// Days kept. Older copies go as new ones come.
const KEEP: usize = 30;
const EVERY: Duration = Duration::from_secs(15 * 60);
/// `*` is `live` or `mock`.
/// `Restore-Backup.ps1` lists the same files. A test compares them.
const FILES: [&str; 30] = [
    "earnings-*.dpapi",
    "jobs-*.dpapi",
    "hangar-*.dpapi",
    "preflight-*.dpapi",
    "incidents-*.dpapi",
    "goal-*.dpapi",
    "gear.dpapi",
    "blueprints-*.json",
    "inventory-*.json",
    "inventory-scan.json",
    "materials-live.json",
    "refinery-*.json",
    "contracts-*.json",
    "crafting-*.json",
    "handins-*.json",
    "links-*.json",
    "outfit-*.json",
    "load-*.json",
    "fitted-*.json",
    "pickups-*.json",
    "tablet-*.json",
    "overlay-*.json",
    "range-*.json",
    "exit-*.json",
    "fps-*.jsonl",
    "trips-*.json",
    "fights-*.json",
    "bridge.json",
    "ship-models.txt",
    "pilot-models.txt",
];

#[derive(Default)]
struct Last {
    at: Option<i64>,
    trouble: Vec<String>,
}
pub struct Backup {
    from: PathBuf,
    to: Option<PathBuf>,
    kind: &'static str,
    last: Mutex<Last>,
}
fn today() -> String {
    // SAFETY: GetLocalTime only writes the structure it is given.
    let t = unsafe {
        let mut t: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}
fn is_day(name: &str) -> bool {
    name.len() == 10
        && name.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 { c == b'-' } else { c.is_ascii_digit() }
        })
}
/// Whether this file could be read back.
fn sound(name: &str, bytes: &[u8]) -> bool {
    let json = |b: &[u8]| serde_json::from_slice::<Value>(b).is_ok();
    if name.ends_with(".dpapi") {
        protect(&mut bytes.to_vec(), false).is_ok_and(|b| json(&b))
    } else if name.ends_with(".json") {
        json(bytes)
    } else {
        !bytes.is_empty()
    }
}
impl Backup {
    pub fn open(mock: bool, folder: Option<String>) -> Self {
        Self {
            from: ".local".into(),
            to: if mock {
                Some(".local/backups".into())
            } else {
                // Another folder than the project, and often another disk.
                folder.map(PathBuf::from).or_else(|| crate::game::backups())
            },
            kind: if mock { "mock" } else { "live" },
            last: Default::default(),
        }
    }
    fn names(&self) -> impl Iterator<Item = String> {
        FILES.iter().map(|f| f.replace('*', self.kind))
    }
    /// Newest first.
    fn days(to: &Path) -> Vec<String> {
        let mut days: Vec<String> = fs::read_dir(to)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().is_dir())
            .filter_map(|f| f.file_name().into_string().ok())
            .filter(|n| is_day(n))
            .collect();
        days.sort_by(|a, b| b.cmp(a));
        days
    }
    /// Bring the copy of this day up to date.
    fn run(&self, day: &str) {
        let mut trouble = vec![];
        let done = self.copy(day, &mut trouble);
        if let Err(e) = &done {
            trouble.push(format!("Not saved: {e}"));
        }
        for t in &trouble {
            tracing::warn!("Backup: {t}");
        }
        let mut last = self.last.lock().unwrap();
        last.trouble = trouble;
        if done.is_ok() {
            last.at = Some(earnings::now());
        }
    }
    fn copy(&self, day: &str, trouble: &mut Vec<String>) -> io::Result<()> {
        let Some(to) = &self.to else {
            return Err(io::Error::other("no folder for this Windows account"));
        };
        let dir = to.join(day);
        fs::create_dir_all(&dir)?;
        for name in self.names() {
            let bytes = match fs::read(self.from.join(&name)) {
                Ok(b) => b,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => {
                    trouble.push(format!("{name} could not be read: {e}"));
                    continue;
                }
            };
            if !sound(&name, &bytes) {
                trouble.push(format!("{name} is damaged, so its last good copy was kept"));
                continue;
            }
            let copy = dir.join(&name);
            if fs::read(&copy).is_ok_and(|old| old == bytes) {
                continue;
            }
            let tmp = dir.join(format!("{name}.tmp"));
            fs::write(&tmp, &bytes)?;
            fs::rename(&tmp, &copy)?;
        }
        for old in Self::days(to).iter().skip(KEEP) {
            // Only what a backup wrote. A folder with anything else in it stays.
            let dir = to.join(old);
            for name in self.names() {
                let _ = fs::remove_file(dir.join(name));
            }
            let _ = fs::remove_dir(dir);
        }
        Ok(())
    }
    fn view(&self) -> Value {
        let last = self.last.lock().unwrap();
        let days = self.to.as_deref().map(Self::days).unwrap_or_default();
        json!({"folder":self.to,"days":days.len(),"oldest":days.last(),"keep":KEEP,
            "last":last.at,"trouble":last.trouble})
    }
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Json(app.backup.view()))
}
/// Save now instead of at the next turn.
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    tokio::task::spawn_blocking(move || {
        let _ = app.feed.earnings.save();
        app.backup.run(&today());
        Json(app.backup.view())
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
pub fn start(app: Arc<App>) {
    tokio::spawn(async move {
        loop {
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || state.backup.run(&today())).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_copy_for_each_day() {
        let root = std::env::temp_dir().join(format!("dogleg-backup-{}", rand::random::<u64>()));
        let b = Backup {
            from: root.join("from"),
            to: Some(root.join("to")),
            kind: "live",
            last: Default::default(),
        };
        fs::create_dir_all(&b.from).unwrap();
        let write = |name: &str, bytes: &[u8]| fs::write(b.from.join(name), bytes).unwrap();
        let copy = |day: &str, name: &str| fs::read(root.join("to").join(day).join(name));
        let sealed = protect(&mut b"[1]".to_vec(), true).unwrap();
        write("earnings-live.dpapi", &sealed);
        write("blueprints-live.json", b"{}");
        // Credentials and other files never go along.
        write("telemetry.dpapi", &sealed);
        b.run("2026-12-01");
        assert_eq!(copy("2026-12-01", "earnings-live.dpapi").unwrap(), sealed);
        assert!(copy("2026-12-01", "telemetry.dpapi").is_err());
        assert_eq!(b.view()["trouble"], json!([]));
        // The copy of the day follows, and a damaged file does not reach it.
        write("blueprints-live.json", b"{\"a\":1}");
        write("earnings-live.dpapi", b"damaged");
        b.run("2026-12-01");
        assert_eq!(copy("2026-12-01", "blueprints-live.json").unwrap(), b"{\"a\":1}");
        assert_eq!(copy("2026-12-01", "earnings-live.dpapi").unwrap(), sealed);
        assert_eq!(b.view()["trouble"].as_array().unwrap().len(), 1);
        // The oldest days go. A folder that holds something else stays.
        write("earnings-live.dpapi", &sealed);
        fs::create_dir_all(root.join("to/notes")).unwrap();
        fs::write(root.join("to/2026-12-01/mine.txt"), b"x").unwrap();
        for day in 2..=31 {
            b.run(&format!("2026-12-{day:02}"));
        }
        b.run("2027-01-01");
        assert!(root.join("to/notes").exists());
        assert!(root.join("to/2026-12-01/mine.txt").exists());
        assert!(!root.join("to/2026-12-02").exists());
        assert!(root.join("to/2026-12-03").exists());
        assert!(is_day(&today()) && !is_day("2026-12-1x"));
        fs::remove_dir_all(root).unwrap();
    }
    /// Runs the real script on a scratch folder, so a record that is backed up
    /// but missing from the script fails here.
    #[test]
    fn the_script_puts_every_record_back() {
        let root = std::env::temp_dir().join(format!("dogleg-restore-{}", rand::random::<u64>()));
        let (local, day) = (root.join(".local"), root.join("copies/2026-12-01"));
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&day).unwrap();
        let script = root.join("Restore-Backup.ps1");
        fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/Restore-Backup.ps1"), &script).unwrap();
        let config = json!({"backup":{"folder":root.join("copies")}});
        fs::write(root.join("config.local.json"), config.to_string()).unwrap();
        let names: Vec<String> = FILES.iter().map(|f| f.replace('*', "live")).collect();
        for name in &names {
            fs::write(day.join(name), format!("saved {name}")).unwrap();
            fs::write(local.join(name), "now").unwrap();
        }
        // Credentials and simulator records never come back, even if present.
        let others = ["telemetry.dpapi", "uex.dpapi", "jobs-mock.dpapi"];
        for name in others {
            fs::write(day.join(name), "saved").unwrap();
        }
        let run = std::process::Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .args(["-Day", "2026-12-01"])
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let missed: Vec<&String> = names
            .iter()
            .filter(|n| fs::read_to_string(local.join(n)).unwrap() != format!("saved {n}"))
            .collect();
        assert!(missed.is_empty(), "Restore-Backup.ps1 does not put back {missed:?}");
        for name in others {
            assert!(!local.join(name).exists(), "{name} was put back");
        }
        let aside = fs::read_dir(&local)
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .find(|p| p.is_dir())
            .unwrap();
        for name in &names {
            assert_eq!(fs::read_to_string(aside.join(name)).unwrap(), "now");
        }
        fs::remove_dir_all(root).unwrap();
    }
}
