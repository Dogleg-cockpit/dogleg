//! A safety net for the game's own bindings and settings. The game keeps them
//! in its user folder, which a patch or a reset can wipe. Whenever one of
//! those files changes, a dated copy goes beside the daily backups, with a
//! list of what changed. The game folder is only ever read. Putting a copy
//! back is the player's own step, with `Restore-Bindings.ps1`.
use crate::{App, bindings, bindings::Book, control::Access, earnings};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

const EVERY: Duration = Duration::from_secs(45);
/// A file written this recently may still be changing.
const SETTLE: Duration = Duration::from_secs(8);
/// The newest copies are all kept. Older ones thin out to the last of each day.
const KEEP: usize = 150;
/// No file of bindings or settings comes near this.
const LARGEST: u64 = 4 << 20;
/// Lines of change kept with one copy.
const LINES: usize = 80;
const BINDINGS: &str = "Profiles/default/actionmaps.xml";
const LAYOUTS: &str = "Controls/Mappings";

enum Names {
    These(&'static [&'static str]),
    Ending(&'static str),
}
/// One folder of the game and the files to copy from it.
struct Source {
    dir: PathBuf,
    /// The folder inside a copy. Empty for the game's own folder.
    under: &'static str,
    names: Names,
}
type Seen = Vec<(String, Option<SystemTime>, u64)>;
#[derive(Default)]
struct Last {
    seen: Seen,
    build: String,
    checked: Option<i64>,
    trouble: Vec<String>,
    note: String,
}
pub struct Safety {
    sources: Vec<Source>,
    manifest: Option<PathBuf>,
    /// The plain copy of the game's default profile.
    defaults: PathBuf,
    to: Option<PathBuf>,
    state: Mutex<Last>,
}

fn stamp_now() -> String {
    // SAFETY: GetLocalTime only writes the structure it is given.
    let t = unsafe {
        let mut t: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!(
        "{:04}-{:02}-{:02}_{:02}{:02}{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}
/// "2026-12-23_013000"
fn is_stamp(name: &str) -> bool {
    name.len() == 17
        && name.bytes().enumerate().all(|(i, c)| match i {
            4 | 7 => c == b'-',
            10 => c == b'_',
            _ => c.is_ascii_digit(),
        })
}
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
/// "key = value" lines of the game's user.cfg.
fn settings(bytes: &[u8]) -> BTreeMap<String, String> {
    text(bytes)
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with(';') || line.starts_with("--") {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            Some((key.trim().to_owned(), value.trim().to_owned()))
        })
        .collect()
}
fn pairs(file: &str, was: &BTreeMap<String, String>, now: &BTreeMap<String, String>) -> Vec<Value> {
    let keys: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
    keys.into_iter()
        .filter(|k| was.get(*k) != now.get(*k))
        .map(|k| {
            json!({"file":file,"name":k,
                "was":was.get(k).map_or("Not set", String::as_str),
                "now":now.get(k).map_or("Not set", String::as_str)})
        })
        .collect()
}
/// What one kind of file is called in the view.
fn kind(rel: &str) -> &'static str {
    match rel {
        BINDINGS => "Bindings",
        "user.cfg" => "user.cfg",
        _ if rel.starts_with("Profiles/") => "Game settings",
        _ if rel.starts_with(LAYOUTS) => "Saved layouts",
        _ if rel.starts_with("customcharacters") => "Characters",
        _ => "Other files",
    }
}
/// What changed from one set of files to the next, in the view's words.
fn changes(book: &Book, was: &BTreeMap<String, Vec<u8>>, now: &BTreeMap<String, Vec<u8>>) -> Vec<Value> {
    let mut out = Vec::new();
    let names: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
    for rel in names {
        let (old, new) = (was.get(rel), now.get(rel));
        if old == new {
            continue;
        }
        let file = kind(rel);
        let name = rel.rsplit('/').next().unwrap_or(rel);
        match (old, new) {
            (Some(old), Some(new)) if rel == BINDINGS => {
                let lines = book.compare(&text(old), &text(new));
                if lines.is_empty() {
                    out.push(json!({"file":file,"name":name,"was":"","now":"Rewritten, same bindings"}));
                }
                out.extend(lines.into_iter().map(|mut line| {
                    line["file"] = json!(file);
                    line
                }));
            }
            (Some(old), Some(new)) if file == "Game settings" => {
                out.extend(pairs(
                    file,
                    &bindings::attributes(&text(old)),
                    &bindings::attributes(&text(new)),
                ));
            }
            (Some(old), Some(new)) if file == "user.cfg" => {
                out.extend(pairs(file, &settings(old), &settings(new)));
            }
            (Some(_), Some(_)) => out.push(json!({"file":file,"name":name,"was":"","now":"Changed"})),
            (None, Some(_)) => out.push(json!({"file":file,"name":name,"was":"","now":"New file"})),
            (Some(_), None) => out.push(json!({"file":file,"name":name,"was":"","now":"No longer in the game folder"})),
            (None, None) => {}
        }
    }
    out
}

impl Safety {
    pub fn open(mock: bool, manifest: &str, folder: Option<String>) -> Self {
        if mock {
            // The simulator copies the sample files and never looks at the game.
            return Self {
                sources: vec![
                    Source {
                        dir: "examples/bindings".into(),
                        under: "Profiles/default",
                        names: Names::These(&["actionmaps.xml"]),
                    },
                    Source {
                        dir: "examples/bindings/layouts".into(),
                        under: LAYOUTS,
                        names: Names::Ending(".xml"),
                    },
                ],
                manifest: None,
                defaults: "examples/bindings/defaultProfile.xml".into(),
                to: Some(".local/backups/game".into()),
                state: Default::default(),
            };
        }
        let live = Path::new(manifest).parent().unwrap_or(Path::new(".")).to_owned();
        let user = live.join("user/client/0");
        Self {
            sources: vec![
                Source {
                    dir: user.join("Profiles/default"),
                    under: "Profiles/default",
                    names: Names::These(&["actionmaps.xml", "attributes.xml", "attributesVR.xml"]),
                },
                Source {
                    dir: user.join(LAYOUTS),
                    under: LAYOUTS,
                    names: Names::Ending(".xml"),
                },
                Source {
                    dir: user.join("customcharacters"),
                    under: "customcharacters",
                    names: Names::Ending(".chf"),
                },
                Source {
                    dir: live.clone(),
                    under: "",
                    names: Names::These(&["user.cfg"]),
                },
            ],
            manifest: Some(PathBuf::from(manifest)),
            defaults: bindings::plain(),
            to: folder
                .map(PathBuf::from)
                .or_else(|| crate::game::backups())
                .map(|root| root.join("game")),
            state: Default::default(),
        }
    }
    /// The game's version, such as "5.0.205.33738".
    fn build(&self) -> String {
        let Some(path) = &self.manifest else {
            return "Simulator".to_owned();
        };
        fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|m| m["Data"]["Version"].as_str().map(str::to_owned))
            .unwrap_or_default()
    }
    /// The files there are now, by their place inside a copy.
    fn files(&self) -> Vec<(String, PathBuf, Option<SystemTime>, u64)> {
        let mut out = Vec::new();
        for source in &self.sources {
            let mut names: Vec<String> = match &source.names {
                Names::These(list) => list.iter().map(|n| (*n).to_owned()).collect(),
                Names::Ending(end) => fs::read_dir(&source.dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|f| f.file_name().into_string().ok())
                    .filter(|n| n.to_ascii_lowercase().ends_with(end))
                    .take(200)
                    .collect(),
            };
            names.sort();
            for name in names {
                let path = source.dir.join(&name);
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                if !meta.is_file() || meta.len() > LARGEST {
                    continue;
                }
                let rel = if source.under.is_empty() {
                    name
                } else {
                    format!("{}/{name}", source.under)
                };
                out.push((rel, path, meta.modified().ok(), meta.len()));
            }
        }
        out
    }
    /// Newest first.
    fn copies(to: &Path) -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(to)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().join("copy.json").is_file())
            .filter_map(|f| f.file_name().into_string().ok())
            .filter(|n| is_stamp(n))
            .collect();
        all.sort_by(|a, b| b.cmp(a));
        all
    }
    fn about(dir: &Path) -> Option<Value> {
        serde_json::from_slice(&fs::read(dir.join("copy.json")).ok()?).ok()
    }
    fn held(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        let Some(about) = Self::about(dir) else {
            return Default::default();
        };
        about["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            // Only names a copy can hold. Never a path out of its folder.
            .filter(|rel| !rel.contains("..") && !rel.contains(':') && !rel.starts_with('/'))
            .filter_map(|rel| Some((rel.to_owned(), fs::read(dir.join(rel)).ok()?)))
            .collect()
    }
    /// Look at the game's files and keep a copy when they changed. `asked` is
    /// the player's own request, which does not wait for a file to settle.
    pub fn check(&self, book: &Book, asked: bool) {
        let found = self.files();
        let seen: Seen = found.iter().map(|f| (f.0.clone(), f.2, f.3)).collect();
        let build = self.build();
        {
            let mut state = self.state.lock().unwrap();
            state.checked = Some(earnings::now());
            if !asked && state.seen == seen && state.build == build {
                return;
            }
        }
        let fresh = found
            .iter()
            .any(|f| f.2.and_then(|at| at.elapsed().ok()).is_some_and(|age| age < SETTLE));
        if fresh && !asked {
            return;
        }
        let (mut trouble, mut note) = (vec![], String::new());
        let done = self.copy(book, &found, &build, asked, &mut trouble, &mut note);
        if let Err(e) = &done {
            trouble.push(format!("Not saved: {e}"));
        }
        for t in &trouble {
            tracing::warn!("Safety net: {t}");
        }
        let mut state = self.state.lock().unwrap();
        state.trouble = trouble;
        state.note = note;
        if done.is_ok() {
            state.seen = seen;
            state.build = build;
        }
    }
    fn copy(
        &self,
        book: &Book,
        found: &[(String, PathBuf, Option<SystemTime>, u64)],
        build: &str,
        asked: bool,
        trouble: &mut Vec<String>,
        note: &mut String,
    ) -> io::Result<()> {
        let Some(to) = &self.to else {
            return Err(io::Error::other("no folder for this Windows account"));
        };
        let mut now: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (rel, path, _, _) in found {
            match fs::read(path) {
                Ok(bytes) => {
                    now.insert(rel.clone(), bytes);
                }
                Err(e) => trouble.push(format!("{rel} could not be read: {e}")),
            }
        }
        // A file the game is halfway through writing is not worth keeping.
        if now.get(BINDINGS).is_some_and(|b| !bindings::is_bindings(&text(b))) {
            trouble.push(
                "The game's bindings file does not read as bindings right now. Your last copy is kept."
                    .to_owned(),
            );
            return Ok(());
        }
        let latest = Self::copies(to).into_iter().next();
        let was = latest.as_deref().map(|name| Self::held(&to.join(name))).unwrap_or_default();
        if !now.contains_key(BINDINGS) {
            if was.contains_key(BINDINGS) {
                trouble.push(
                    "The game has no saved bindings file right now. Your last copy is kept."
                        .to_owned(),
                );
            }
            // Without the bindings there is nothing worth a new copy.
            return Ok(());
        }
        let same = was == now;
        let patched = latest
            .as_deref()
            .and_then(|name| Self::about(&to.join(name)))
            .is_some_and(|about| about["build"].as_str().is_some_and(|b| b != build));
        if same && !patched {
            if asked {
                *note = "Nothing has changed since the last copy.".to_owned();
            }
            return Ok(());
        }
        let name = stamp_now();
        let dir = to.join(&name);
        if dir.exists() {
            return Ok(());
        }
        let building = to.join(format!("{name}.part"));
        let _ = fs::remove_dir_all(&building);
        for (rel, bytes) in &now {
            let path = building.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, bytes)?;
        }
        let lines = if latest.is_some() { changes(book, &was, &now) } else { vec![] };
        let why = match (&latest, patched, asked) {
            (None, _, _) => "First copy",
            (_, true, _) => "After a game update",
            (_, _, true) => "You asked",
            _ => "Files changed",
        };
        let about = json!({
            "at": earnings::now(), "build": build, "why": why,
            "files": now.keys().collect::<Vec<_>>(),
            "count": lines.len(),
            "changes": lines.iter().take(LINES).collect::<Vec<_>>(),
        });
        fs::write(building.join("copy.json"), serde_json::to_vec_pretty(&about)?)?;
        fs::rename(&building, &dir)?;
        *note = "Copy saved.".to_owned();
        Self::thin(to, KEEP);
        Ok(())
    }
    /// Past the newest `keep`, only the last copy of each day stays.
    fn thin(to: &Path, keep: usize) {
        let all = Self::copies(to);
        let mut days: BTreeSet<&str> = BTreeSet::new();
        for (i, name) in all.iter().enumerate() {
            let first_of_day = days.insert(&name[..10]);
            if i < keep || first_of_day {
                continue;
            }
            // Only what a copy wrote. A folder with anything else in it stays.
            let dir = to.join(name);
            for rel in Self::held(&dir).keys() {
                let _ = fs::remove_file(dir.join(rel));
            }
            let _ = fs::remove_file(dir.join("copy.json"));
            for sub in ["Profiles/default", "Profiles", LAYOUTS, "Controls", "customcharacters", ""] {
                let _ = fs::remove_dir(dir.join(sub));
            }
        }
    }
    /// Keep the game's own default bindings of each build, to tell what a
    /// patch changed. Only a copy at least as new as the game archive counts.
    fn keep_defaults(&self) {
        let (Some(to), Some(manifest)) = (&self.to, &self.manifest) else {
            return;
        };
        let build = self.build();
        let modified = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
        let archive = manifest.parent().map(|live| live.join("Data.p4k"));
        let (Some(plain), Some(archive)) = (modified(&self.defaults), archive.as_deref().and_then(modified))
        else {
            return;
        };
        if build.is_empty() || plain < archive || !build.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
            return;
        }
        let dir = to.join("defaults");
        let copy = dir.join(format!("{build}.xml"));
        if copy.exists() {
            return;
        }
        let done = fs::create_dir_all(&dir).and_then(|_| fs::copy(&self.defaults, &copy));
        if let Err(e) = done {
            tracing::warn!("Safety net: the game's default bindings were not kept: {e}");
        }
    }
    /// The last two builds whose default bindings are kept, older first.
    fn builds(to: &Path) -> Vec<(String, PathBuf)> {
        let mut all: Vec<(SystemTime, String, PathBuf)> = fs::read_dir(to.join("defaults"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| {
                let name = f.file_name().into_string().ok()?;
                let build = name.strip_suffix(".xml")?.to_owned();
                Some((f.metadata().ok()?.modified().ok()?, build, f.path()))
            })
            .collect();
        all.sort();
        let from = all.len().saturating_sub(2);
        all.drain(from..).map(|(_, build, path)| (build, path)).collect()
    }
    fn view(&self, book: &Book) -> Value {
        let found = self.files();
        let read = |rel: &str| {
            found
                .iter()
                .find(|f| f.0 == rel)
                .and_then(|f| fs::read(&f.1).ok())
                .map(|b| text(&b))
        };
        let active = read(BINDINGS);
        let millis = |at: Option<SystemTime>| {
            at.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
        };
        // Each layout saved from the game, against what the game has loaded.
        let layouts: Vec<Value> = found
            .iter()
            .filter(|f| f.0.starts_with(LAYOUTS))
            .filter_map(|f| {
                let saved = text(&fs::read(&f.1).ok()?);
                let file = f.0.rsplit('/').next().unwrap_or(&f.0).to_owned();
                let lines = active.as_deref().map(|a| book.compare(a, &saved)).unwrap_or_default();
                Some(json!({
                    "file": file,
                    "name": bindings::profile_name(&saved).unwrap_or_else(|| file.clone()),
                    "at": millis(f.2), "count": lines.len(),
                    "changes": lines.into_iter().take(LINES).collect::<Vec<_>>(),
                }))
            })
            .collect();
        let copies: Vec<Value> = self
            .to
            .as_deref()
            .map(Self::copies)
            .unwrap_or_default()
            .into_iter()
            .take(60)
            .filter_map(|name| {
                let mut about = Self::about(&self.to.as_ref()?.join(&name))?;
                about["id"] = json!(name);
                about["files"] = json!(about["files"].as_array().map_or(0, Vec::len));
                Some(about)
            })
            .collect();
        let patch = self.to.as_deref().map(Self::builds).filter(|b| b.len() == 2).and_then(|b| {
            let (old, new) = (fs::read(&b[0].1).ok()?, fs::read(&b[1].1).ok()?);
            let mut out = book.patch(&text(&old), &text(&new));
            out["from"] = json!(b[0].0);
            out["to"] = json!(b[1].0);
            Some(out)
        });
        let state = self.state.lock().unwrap();
        json!({
            "folder": self.to, "build": self.build(), "watching": found.len(),
            "bindings": active.is_some(),
            "checked": state.checked, "trouble": state.trouble, "note": state.note,
            "copies": copies, "layouts": layouts, "patch": patch, "keep": KEEP,
        })
    }
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    tokio::task::spawn_blocking(move || Json(app.safety.view(&app.feed.bridge.book)))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    action: String,
}
/// Keep a copy now instead of at the next change.
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(ask): Json<Ask>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if ask.action != "copy" {
        return Err(StatusCode::BAD_REQUEST);
    }
    tokio::task::spawn_blocking(move || {
        let book = &app.feed.bridge.book;
        app.safety.check(book, true);
        Json(app.safety.view(book))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
pub fn start(app: Arc<App>) {
    tokio::spawn(async move {
        let mut build = String::new();
        loop {
            let state = app.clone();
            let now = tokio::task::spawn_blocking(move || {
                state.safety.check(&state.feed.bridge.book, false);
                state.safety.build()
            })
            .await
            .unwrap_or_default();
            // A patch landed while the server ran: read its default bindings.
            if now != build && !build.is_empty() && app.safety.manifest.is_some() {
                if let Err(why) = crate::profile::refresh().await {
                    tracing::warn!("Safety net: default bindings not read after the update: {why}");
                }
            }
            build = now;
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || state.safety.keep_defaults()).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::tests::{DEFAULTS, PROFILE};
    fn net(root: &Path) -> Safety {
        Safety {
            sources: vec![
                Source {
                    dir: root.join("game/Profiles/default"),
                    under: "Profiles/default",
                    names: Names::These(&["actionmaps.xml", "attributes.xml"]),
                },
                Source {
                    dir: root.join("game/Controls/Mappings"),
                    under: LAYOUTS,
                    names: Names::Ending(".xml"),
                },
                Source {
                    dir: root.join("game"),
                    under: "",
                    names: Names::These(&["user.cfg"]),
                },
            ],
            manifest: None,
            defaults: DEFAULTS.into(),
            to: Some(root.join("to")),
            state: Default::default(),
        }
    }
    #[test]
    fn a_copy_for_each_change() {
        let root = std::env::temp_dir().join(format!("dogleg-safety-{}", rand::random::<u64>()));
        let s = net(&root);
        let book = Book::files(Some(PROFILE.into()), Some(DEFAULTS.into()));
        let game = root.join("game");
        fs::create_dir_all(game.join("Profiles/default")).unwrap();
        fs::create_dir_all(game.join("Controls/Mappings")).unwrap();
        let sample = fs::read_to_string(PROFILE).unwrap();
        let put = |rel: &str, text: &str| fs::write(game.join(rel), text).unwrap();
        // Nothing to copy yet, and nothing is written.
        s.check(&book, true);
        assert!(Safety::copies(&root.join("to")).is_empty());
        put("Profiles/default/actionmaps.xml", &sample);
        put("Profiles/default/attributes.xml", "<Attributes><Attr name=\"FOV\" value=\"90\"/></Attributes>");
        put("user.cfg", "g_language = english\n");
        put("secret.txt", "never copied");
        s.check(&book, true);
        let copies = Safety::copies(&root.join("to"));
        assert_eq!(copies.len(), 1);
        let first = root.join("to").join(&copies[0]);
        assert_eq!(fs::read_to_string(first.join(BINDINGS)).unwrap(), sample);
        assert!(first.join("user.cfg").is_file() && !first.join("secret.txt").exists());
        assert_eq!(Safety::about(&first).unwrap()["why"], "First copy");
        // The same files again make no second copy.
        s.check(&book, true);
        assert_eq!(Safety::copies(&root.join("to")).len(), 1);
        assert_eq!(s.view(&book)["note"], "Nothing has changed since the last copy.");
        // A rebind, a setting and a new layout: one copy that says what changed.
        let moved = sample.replace("js3_hat1_down", "js3_button7").replace(
            "<rebind input=\"kb1_np_4\"/>",
            "<rebind input=\"kb1_ \"/>",
        );
        assert_ne!(moved, sample);
        put("Profiles/default/actionmaps.xml", &moved);
        put("Profiles/default/attributes.xml", "<Attributes><Attr name=\"FOV\" value=\"100\"/></Attributes>");
        put("Controls/Mappings/layout_mine_exported.xml", &sample.replace("profileName=\"default\"", "profileName=\"Mine\""));
        // The copy is named by the second.
        std::thread::sleep(Duration::from_millis(1100));
        s.check(&book, true);
        let copies = Safety::copies(&root.join("to"));
        assert_eq!(copies.len(), 2);
        let about = Safety::about(&root.join("to").join(&copies[0])).unwrap();
        assert_eq!(about["why"], "You asked");
        let lines = about["changes"].as_array().unwrap();
        let line = |name: &str| lines.iter().find(|l| l["name"] == name).unwrap_or(&Value::Null);
        assert_eq!(line("Engineering assignment reset")["was"], "JS3 Hat 1 down");
        assert_eq!(line("Engineering assignment reset")["now"], "JS3 Button 7");
        assert_eq!(line("Shield raise level left")["now"], "KB1 cleared");
        assert_eq!(line("FOV")["was"], "90");
        assert_eq!(line("FOV")["file"], "Game settings");
        assert_eq!(line("layout_mine_exported.xml")["now"], "New file");
        assert_eq!(about["count"], 4);
        // The saved layout is the old bindings, so loading it would undo both.
        let view = s.view(&book);
        assert_eq!(view["layouts"][0]["name"], "Mine");
        assert_eq!(view["layouts"][0]["count"], 2);
        assert_eq!(view["copies"].as_array().unwrap().len(), 2);
        assert_eq!(view["copies"][0]["files"], 4);
        // A file cut off while the game writes it is not kept, and the wiped
        // folder of a patch leaves the last copy alone.
        put("Profiles/default/actionmaps.xml", "<Act");
        std::thread::sleep(Duration::from_millis(1100));
        s.check(&book, true);
        fs::remove_file(game.join("Profiles/default/actionmaps.xml")).unwrap();
        s.check(&book, true);
        assert_eq!(Safety::copies(&root.join("to")).len(), 2);
        assert_eq!(s.view(&book)["bindings"], false);
        assert!(s.view(&book)["trouble"][0].as_str().unwrap().contains("no saved bindings"));
        // Old copies thin out to one a day. A folder that holds more stays.
        let to = root.join("to");
        for day in 1..=3 {
            for hour in 0..3 {
                let dir = to.join(format!("2026-11-{day:02}_{hour:02}0000"));
                fs::create_dir_all(dir.join("Profiles/default")).unwrap();
                fs::write(dir.join(BINDINGS), "x").unwrap();
                fs::write(dir.join("copy.json"), format!("{{\"files\":[\"{BINDINGS}\"]}}")).unwrap();
            }
        }
        fs::write(to.join("2026-11-01_000000/mine.txt"), "x").unwrap();
        assert_eq!(Safety::copies(&to).len(), 11);
        Safety::thin(&to, KEEP);
        assert_eq!(Safety::copies(&to).len(), 11);
        // The two newest stay whatever their day, then the last of each day.
        Safety::thin(&to, 2);
        let left = Safety::copies(&to);
        assert_eq!(left.len(), 5);
        assert_eq!(left[2..], ["2026-11-03_020000", "2026-11-02_020000", "2026-11-01_020000"]);
        assert!(!to.join("2026-11-03_000000").exists());
        assert!(to.join("2026-11-01_000000/mine.txt").exists());
        assert!(is_stamp(&stamp_now()) && !is_stamp("2026-11-01") && !is_stamp("2026-11-01_00000x"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn what_a_patch_changed() {
        let book = Book::files(Some(PROFILE.into()), Some(DEFAULTS.into()));
        let old = fs::read_to_string(DEFAULTS).unwrap();
        let new = old
            .replace("keyboard=\"f8\"", "keyboard=\"f9\"")
            .replace("name=\"v_power_toggle\"", "name=\"v_power_switch\"");
        assert_ne!(new, old);
        let patch = book.patch(&old, &new);
        let names = |list: &str| -> Vec<String> {
            patch[list]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["name"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(names("added"), ["Power switch"]);
        assert_eq!(names("removed"), ["Power toggle"]);
        assert_eq!(names("changed"), ["Engineering assignment reset"]);
        assert_eq!(patch["changed"][0]["was"], "keyboard F8");
        assert_eq!(patch["changed"][0]["now"], "keyboard F9");
        assert_eq!(book.patch(&old, &old), json!({"added":[],"removed":[],"changed":[]}));
    }
}
