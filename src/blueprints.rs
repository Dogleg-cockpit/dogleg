//! Which crafting blueprints the player has. The game announces each one in its
//! log and keeps the logs of past sessions, so the list is built from those
//! files, opened for reading. The player can correct it by hand.
use crate::{
    App,
    contracts::{self, Got},
    control::Access,
    fixed::Fixed,
    game, earnings,
};
use axum::{
    Json,
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
    sync::{Arc, LazyLock},
    time::Duration,
};

static TABLE: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(crate::tables::BLUEPRINTS).expect("valid blueprint table")
});
/// What the pages need of it. The contract ids stay here.
static SHOWN: LazyLock<Fixed> = LazyLock::new(|| {
    let mut table = TABLE.clone();
    table.as_object_mut().map(|t| t.remove("contracts"));
    for list in table["sources"].as_array_mut().into_iter().flatten().filter_map(|s| s["lists"].as_array_mut()).flatten() {
        list.as_object_mut().map(|l| l.remove("ids"));
    }
    Fixed::of(&table)
});
/// Blueprint ids by the name the game shows. A few names belong to two.
static NAMES: LazyLock<HashMap<String, Vec<&'static str>>> = LazyLock::new(|| {
    let mut names: HashMap<String, Vec<_>> = HashMap::new();
    for item in items() {
        let name = item["name"].as_str().unwrap_or_default();
        names.entry(plain(name)).or_default().push(id(item));
    }
    names
});
/// Whether a contract can hand out blueprints.
pub fn pays(id: &str) -> bool {
    TABLE["contracts"][id].as_i64().is_some_and(|n| n >= 0)
}
pub fn items() -> &'static [Value] {
    TABLE["items"].as_array().map_or(&[], Vec::as_slice)
}
fn id(item: &'static Value) -> &'static str {
    item["id"].as_str().unwrap_or_default()
}
/// Letters and digits only, without the `[E-S1]` marks a language pack adds.
fn plain(name: &str) -> String {
    let mut depth = 0;
    name.chars()
        .filter(|c| {
            depth += i32::from(*c == '[');
            let keep = depth == 0;
            depth -= i32::from(*c == ']' && depth > 0);
            keep
        })
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Raised when the old logs hold something new to read. 1: which contract gave
/// each blueprint.
const READING: u32 = 1;
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    /// By plain name, with the first time each was announced.
    got: BTreeMap<String, Got>,
    /// The player's own corrections, by blueprint id.
    marks: BTreeMap<String, bool>,
    /// Finished session logs already read.
    read: BTreeSet<String>,
    /// The `READING` those logs were read with.
    reading: u32,
}
impl Book {
    fn note(&mut self, got: &Got) -> bool {
        let key = plain(&got.name);
        let known = self.got.get(&key).is_some_and(|old| {
            old.at < got.at || old.at == got.at && (!old.from.is_empty() || got.from.is_empty())
        });
        if !known {
            self.got.insert(key, got.clone());
        }
        !known
    }
    /// Blueprint id to the time it was received, blank when not known.
    fn have(&self) -> BTreeMap<&str, &str> {
        let mut have = BTreeMap::new();
        for item in items().iter().filter(|i| i["start"] == true) {
            have.insert(id(item), "");
        }
        for (key, got) in &self.got {
            for id in NAMES.get(key).into_iter().flatten() {
                have.insert(id, &got.at);
            }
        }
        have
    }
    /// `have` with the player's own corrections.
    fn owned(&self) -> BTreeMap<&str, &str> {
        let mut have = self.have();
        for (id, want) in &self.marks {
            if *want {
                have.entry(id).or_insert("");
            } else {
                have.remove(id.as_str());
            }
        }
        have
    }
    fn mark(&mut self, id: &str, want: bool) {
        if self.have().contains_key(id) == want {
            self.marks.remove(id);
        } else {
            self.marks.insert(id.into(), want);
        }
    }
}
#[cfg(test)]
pub fn version() -> &'static Value {
    &TABLE["version"]
}
pub struct Library {
    path: String,
    book: Mutex<Book>,
    /// Old logs still to read.
    left: Mutex<usize>,
    /// The installed game's version when the table is from another one.
    patched: Mutex<Option<String>>,
}
impl Library {
    pub fn open(mock: bool) -> Self {
        Self::at(format!(
            ".local/blueprints-{}.json",
            if mock { "mock" } else { "live" }
        ))
    }
    fn at(path: String) -> Self {
        let mut book: Book = crate::store::get(&path);
        if book.reading < READING {
            book.read.clear();
            book.reading = READING;
        }
        Self {
            path,
            book: Mutex::new(book),
            left: Mutex::new(0),
            patched: Mutex::new(None),
        }
    }
    /// Change a copy, write it, and keep it only when the write worked.
    fn edit(&self, change: impl FnOnce(&mut Book)) -> std::io::Result<()> {
        let mut book = self.book.lock().unwrap();
        let mut next = book.clone();
        change(&mut next);
        crate::store::put(&self.path, serde_json::to_vec(&next)?)?;
        *book = next;
        Ok(())
    }
    /// Add what this session announced so far.
    fn session(&self, notes: &[Got]) {
        let mut trial = self.book.lock().unwrap().clone();
        let mut fresh = false;
        for n in notes {
            fresh |= trial.note(n);
        }
        if fresh {
            let _ = self.edit(|book| {
                for n in notes {
                    book.note(n);
                }
            });
        }
    }
    /// Read the logs of finished sessions, each one once.
    fn backups(&self, dir: &Path) {
        let Ok(files) = fs::read_dir(dir) else { return };
        let mut fresh: Vec<_> = {
            let book = self.book.lock().unwrap();
            files
                .flatten()
                .filter(|f| {
                    let name = f.file_name().to_string_lossy().into_owned();
                    // The game may still be copying a file this young.
                    let settled = f
                        .metadata()
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() > 30));
                    name.ends_with(".log") && settled && !book.read.contains(&name)
                })
                .collect()
        };
        fresh.sort_by_key(fs::DirEntry::file_name);
        // Save now and then, so a restart does not begin again.
        for (n, batch) in fresh.chunks(20).enumerate() {
            *self.left.lock().unwrap() = fresh.len() - n * 20;
            let mut found = vec![];
            let mut names = vec![];
            for file in batch {
                if let Ok(list) = contracts::received(&file.path()) {
                    found.extend(list);
                    names.push(file.file_name().to_string_lossy().into_owned());
                }
            }
            let _ = self.edit(|book| {
                for got in &found {
                    book.note(got);
                }
                book.read.extend(names);
            });
        }
        *self.left.lock().unwrap() = 0;
    }
    /// Blueprint id to the time it was received, blank when not known.
    pub fn owned(&self) -> BTreeMap<String, String> {
        let book = self.book.lock().unwrap();
        book.owned().into_iter().map(|(id, at)| (id.to_owned(), at.to_owned())).collect()
    }
    /// The ones first received in that time, oldest first.
    pub fn between(&self, from: i64, to: i64) -> Vec<Got> {
        let book = self.book.lock().unwrap();
        let mut list: Vec<(i64, &Got)> = book
            .got
            .values()
            .filter_map(|g| Some((earnings::stamp(&g.at)?, g)))
            .filter(|(at, _)| (from..=to).contains(at))
            .collect();
        list.sort_by_key(|(at, _)| *at);
        list.into_iter().map(|(_, got)| got.clone()).collect()
    }
    /// Compare the table with the installed game. `text` is its manifest.
    fn compare(&self, text: &[u8]) {
        let Ok(build) = serde_json::from_slice::<Value>(text) else {
            return;
        };
        if let Some(version) = build["Data"]["Version"].as_str() {
            *self.patched.lock().unwrap() =
                (TABLE["version"] != version).then(|| version.to_owned());
        }
    }
    /// The blueprints a contract of that kind can give, the missing ones first.
    /// Null when the game files do not say, which is not the same as none.
    pub fn gives(&self, kind: Option<&str>) -> Value {
        let Some(list) = kind.and_then(|k| TABLE["contracts"][k].as_i64()) else {
            return Value::Null;
        };
        self.list(list)
    }
    /// The same by the number of a list. -1 stands for none.
    pub fn list(&self, list: i64) -> Value {
        let list = usize::try_from(list).map_or(&Value::Null, |n| &TABLE["lists"][n]);
        let book = self.book.lock().unwrap();
        let have = book.owned();
        let mut rows: Vec<(bool, &str, &Value)> = list["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| items().get(n.as_u64()? as usize))
            .map(|i| (have.contains_key(id(i)), i["name"].as_str().unwrap_or_default(), &i["size"]))
            .collect();
        rows.sort_unstable_by_key(|r| (r.0, r.1));
        json!({
            "items":rows.iter().map(|(have, name, size)| json!({"name":name,"have":have,"size":size})).collect::<Vec<_>>(),
            "more":list["more"].as_u64().unwrap_or(0),
            "patched":*self.patched.lock().unwrap(),
        })
    }
    /// `session` is when the last play session began and whether it goes on.
    fn view(&self, control: bool, session: Option<(i64, bool)>) -> Value {
        let book = self.book.lock().unwrap();
        let have = book.owned();
        // Blueprint id to the contract that gave it.
        let mut from = Map::new();
        for (key, got) in book.got.iter().filter(|(_, got)| !got.from.is_empty()) {
            for id in NAMES.get(key).into_iter().flatten() {
                from.insert((*id).to_owned(), json!(got.from));
            }
        }
        // Announced names this build of the game no longer has.
        let other: Vec<_> = book
            .got
            .iter()
            .filter(|(key, _)| !NAMES.contains_key(*key))
            .map(|(_, got)| got)
            .collect();
        json!({"have":have,"from":from,"other":other,"left":*self.left.lock().unwrap(),
            "patched":*self.patched.lock().unwrap(),
            "session":session.map(|(start, open)| json!({"start":start,"open":open})),
            "control":control})
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    id: String,
    have: bool,
}
pub async fn table(asked: HeaderMap) -> Response {
    SHOWN.answer(&asked)
}
fn view(app: &App, control: bool) -> Value {
    let system = {
        let frame = app.feed.display.borrow();
        frame["data"]["location"].as_str().and_then(system)
    };
    let session = app.feed.earnings.latest(earnings::now());
    let mut view = app.blueprints.view(control, session);
    view["system"] = json!(system);
    // The missions the player's rank does not get, by the row of the page.
    let points = crate::ranks::plain(&crate::handins::ranks(app));
    let mut closed = Map::new();
    for (n, source) in TABLE["sources"].as_array().into_iter().flatten().enumerate() {
        for list in source["lists"].as_array().into_iter().flatten() {
            let ids = list["ids"].as_array().into_iter().flatten().filter_map(Value::as_str);
            if let Some(why) = crate::ranks::verdict(ids, &points, false) {
                closed.insert(format!("{n}-{}", list["list"]), why);
            }
        }
    }
    view["closed"] = closed.into();
    view
}
/// The star system of a location, which the game sends outermost first.
fn system(location: &str) -> Option<&'static str> {
    let first = location.split('/').next()?.trim().to_lowercase();
    ["Stanton", "Pyro", "Nyx"]
        .into_iter()
        .find(|s| first.split_whitespace().next() == Some(&s.to_lowercase()))
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Json<Value> {
    Json(view(&app, access.control))
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(mark): Json<Mark>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if !items().iter().any(|i| id(i) == mark.id) {
        return Err(StatusCode::NOT_FOUND);
    }
    app.blueprints
        .edit(|book| book.mark(&mark.id, mark.have))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(view(&app, true)))
}
pub fn start(app: Arc<App>) {
    tokio::spawn(async move {
        // The contracts reader fills this session's list first.
        for turn in 0u32.. {
            tokio::time::sleep(Duration::from_secs(3)).await;
            let state = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let notes = state.contracts.blueprints();
                state.blueprints.session(&notes);
                if turn.is_multiple_of(20) && !state.feed.simulated {
                    if let Ok(text) = fs::read(game::file("build_manifest.id")) {
                        state.blueprints.compare(&text);
                    }
                    state
                        .blueprints
                        .backups(&game::old_logs());
                }
            })
            .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn library() -> Library {
        let name = format!("dogleg-blueprints-{}.json", rand::random::<u64>());
        Library::at(std::env::temp_dir().join(name).to_str().unwrap().into())
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn table_is_complete() {
        let sources = TABLE["sources"].as_array().unwrap().len() as u64;
        assert!(items().len() > 1000 && sources > 100);
        let rule = &TABLE["dismantle"];
        assert!((0.01..=1.).contains(&rule["share"].as_f64().unwrap()));
        assert!(rule["never"].as_array().unwrap().iter().all(Value::is_string));
        let mut ids = BTreeSet::new();
        for item in items() {
            assert!(ids.insert(id(item)), "{item} appears twice");
            assert!(!item["needs"].as_array().unwrap().is_empty(), "{item}");
            for n in item["from"].as_array().unwrap() {
                assert!(n.as_u64().unwrap() < sources);
            }
        }
    }
    /// The lists behind the contract ids say the same as the blueprints do.
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn lists_match_the_table() {
        let lists = TABLE["lists"].as_array().unwrap();
        for (n, source) in TABLE["sources"].as_array().unwrap().iter().enumerate() {
            let mut listed = BTreeSet::new();
            for one in source["lists"].as_array().unwrap() {
                for i in lists[one["list"].as_u64().unwrap() as usize]["items"].as_array().unwrap() {
                    listed.insert(id(&items()[i.as_u64().unwrap() as usize]));
                }
            }
            let named: BTreeSet<_> = items()
                .iter()
                .filter(|i| i["from"].as_array().unwrap().contains(&json!(n)))
                .map(id)
                .collect();
            assert_eq!(listed, named, "{source}");
        }
        let contracts = TABLE["contracts"].as_object().unwrap();
        assert!(contracts.len() > 3000);
        assert!(contracts.values().all(|n| n.as_i64().unwrap() < lists.len() as i64));
        let shown: Value = serde_json::from_slice(SHOWN.text()).unwrap();
        assert!(shown.get("contracts").is_none() && shown.get("lists").is_some());
    }
    #[test]
    fn star_systems() {
        assert_eq!(system("Stanton / microTech"), Some("Stanton"));
        assert_eq!(system("Nyx System / Delamar / Levski"), Some("Nyx"));
        assert_eq!(system("Pyro"), Some("Pyro"));
        assert_eq!(system("Levski"), None);
        assert_eq!(system(""), None);
        // Each list of a mission names its systems, or says it is unsure.
        for source in TABLE["sources"].as_array().unwrap() {
            for one in source["lists"].as_array().unwrap() {
                let systems = one["systems"].as_array().unwrap();
                assert!(!systems.is_empty() || one["unsure"] == true, "{source}");
                assert!(systems.iter().all(|s| system(s.as_str().unwrap()).is_some()));
            }
        }
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn contract_gives() {
        let library = library();
        let kind = Some("706aedbf-efdb-44f6-b075-f5d0d775ce37");
        let missing = |v: &Value| {
            let rows = v["items"].as_array().unwrap();
            rows.iter().filter(|r| r["have"] == false).count()
        };
        let before = library.gives(kind);
        let got = Got {
            name: "Testudo Legs Earthshake".into(),
            at: "2026-12-21T19:51:01.000Z".into(),
            from: String::new(),
        };
        library.session(&[got]);
        let after = library.gives(kind);
        assert_eq!(missing(&after) + 1, missing(&before));
        // The ones to get come first.
        assert_eq!(after["items"][0]["have"], false);
        // None in the files, and not in the files, are two answers.
        let none = library.gives(Some("4714f336-ac92-861b-8ec8-598c9b915f8b"));
        assert_eq!(none["items"], json!([]));
        assert!(library.gives(Some("new-in-a-patch")).is_null() && library.gives(None).is_null());
        // A list from another build of the game says so.
        assert!(after["patched"].is_null());
        library.compare(br#"{"Data":{"Version":"9.9.9.9"}}"#);
        assert_eq!(library.gives(kind)["patched"], "9.9.9.9");
        let same = json!({"Data":{"Version":TABLE["version"]}}).to_string();
        library.compare(same.as_bytes());
        assert!(library.gives(kind)["patched"].is_null());
        let _ = fs::remove_file(&library.path);
    }
    #[test]
    fn names_match_without_marks() {
        assert_eq!(plain("[E-S1] Dominance-1 Scattergun"), "dominance1scattergun");
        assert_eq!(plain("a] b [c"), "ab");
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn received_and_marked() {
        let library = library();
        let have = |id: &str| library.view(true, None)["have"].get(id).cloned();
        let arms = NAMES[&plain("Testudo Arms Earthshake")][0];
        assert!(have(arms).is_none() && have("behr_pistol_ballistic_01").is_some());
        let got = |name: &str, day: u8, from: &str| Got {
            name: name.into(),
            at: format!("2026-12-{day:02}T10:00:00.000Z"),
            from: from.into(),
        };
        library.session(&[got("Testudo Arms Earthshake", 7, ""), got("Gone From The Game", 7, "")]);
        // A later reading adds the contract. The first announcement keeps its date.
        library.session(&[got("Testudo Arms Earthshake", 7, "Sample Hunt")]);
        library.session(&[got("Testudo Arms Earthshake", 7, "")]);
        library.session(&[got("Testudo Arms Earthshake", 9, "Another Hunt")]);
        assert_eq!(library.view(true, None)["from"][arms], "Sample Hunt");
        assert_eq!(library.view(true, Some((5, true)))["session"]["start"], 5);
        assert_eq!(have(arms).unwrap(), "2026-12-07T10:00:00.000Z");
        assert_eq!(library.view(true, None)["other"][0]["name"], "Gone From The Game");
        let day = crate::earnings::stamp("2026-12-07T00:00:00.000Z").unwrap();
        assert_eq!(library.between(day, day + 86_400_000).len(), 2);
        assert!(library.between(day + 86_400_000, day + 3 * 86_400_000).is_empty());
        library.edit(|b| b.mark(arms, false)).unwrap();
        assert!(have(arms).is_none());
        // Taking a correction back leaves none behind, and a restart keeps the list.
        library.edit(|b| b.mark(arms, true)).unwrap();
        let again = Library::at(library.path.clone());
        assert!(again.book.lock().unwrap().marks.is_empty());
        assert!(again.view(true, None)["have"].get(arms).is_some());
        let _ = fs::remove_file(&library.path);
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn old_logs_are_read_once() {
        let library = library();
        let dir = std::env::temp_dir().join(format!("dogleg-logs-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let log = dir.join("Game Build(1).log");
        fs::write(&log, include_str!("../examples/contracts/Game.log.txt")).unwrap();
        library.backups(&dir);
        assert!(library.book.lock().unwrap().got.is_empty(), "still settling");
        let past = std::time::SystemTime::now() - Duration::from_secs(60);
        let file = fs::File::options().write(true).open(&log).unwrap();
        file.set_modified(past).unwrap();
        drop(file);
        library.backups(&dir);
        let legs = NAMES[&plain("Testudo Legs Earthshake")][0];
        assert!(library.view(true, None)["have"].get(legs).is_some());
        assert_eq!(library.book.lock().unwrap().read.len(), 1);
        assert_eq!(library.view(true, None)["from"][legs], "Recover Personal Data");
        // A list from before contracts were read goes through the logs again.
        library.edit(|b| b.reading = 0).unwrap();
        assert!(Library::at(library.path.clone()).book.lock().unwrap().read.is_empty());
        fs::remove_dir_all(&dir).unwrap();
        let _ = fs::remove_file(&library.path);
    }
    /// Reads this PC's own logs. Prints names only.
    #[test]
    #[ignore]
    fn local_logs() {
        let library = library();
        let start = std::time::Instant::now();
        library.backups(&game::old_logs());
        let view = library.view(true, None);
        println!(
            "{} with {} from a contract in {:?}, unmatched {}",
            view["have"].as_object().unwrap().len(),
            view["from"].as_object().unwrap().len(),
            start.elapsed(),
            view["other"]
        );
        let _ = fs::remove_file(&library.path);
    }
}
