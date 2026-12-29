//! Only declarative dashboard layout preferences are shared. No credentials or input state.
use crate::{
    App,
    control::{Access, DECK},
};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, sync::Arc};

#[derive(Default, Serialize, Deserialize)]
struct Book {
    revision: u64,
    entries: BTreeMap<String, Entry>,
}
#[derive(Serialize, Deserialize)]
struct Entry {
    revision: u64,
    value: Value,
}
pub struct Layouts {
    preview: crate::keep::Mutex<Option<(std::time::Instant, Value)>>,
    path: String,
    book: crate::keep::Mutex<Book>,
}
impl Layouts {
    pub fn open(mock: bool) -> anyhow::Result<Self> {
        let path = format!(".local/tablet-{}.json", if mock { "mock" } else { "live" });
        let book = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Book::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            preview: Default::default(),
            path,
            book: crate::keep::Mutex::new(book),
        })
    }
}
/// One alert with the player's own settings applied.
pub struct Rule {
    pub label: String,
    pub enabled: bool,
    pub limit: Option<u64>,
    pub color: u32,
}
fn as_rule(def: &Value, own: Option<&Value>) -> Rule {
    let field = |k: &str| own.map_or(&def[k], |o| &o[k]);
    Rule {
        label: def["label"].as_str().unwrap_or_default().into(),
        enabled: own.is_none_or(|o| o["enabled"] == true),
        limit: field("limit").as_u64(),
        color: field("color")
            .as_str()
            .and_then(|s| u32::from_str_radix(s.strip_prefix('#')?, 16).ok())
            .unwrap_or(0x744210),
    }
}
#[cfg(test)]
pub fn default_rule(id: &str) -> Rule {
    as_rule(alert(id).unwrap(), None)
}
impl Layouts {
    pub fn rule(&self, id: &str) -> Rule {
        let book = self.book.lock().unwrap();
        let own = book.entries.get(&format!("alert.{id}")).map(|e| &e.value);
        as_rule(alert(id).unwrap_or(&Value::Null), own.filter(|v| v.is_object()))
    }
    /// The latest reading, with an alert test while one runs.
    pub fn frame(&self, feed: &crate::feed::Feed, control: bool) -> Value {
        let mut frame = feed.display.borrow().clone();
        let mut test = self.preview.lock().unwrap();
        if let Some((start, value)) = test.as_ref() {
            if start.elapsed().as_secs() < 15 {
                frame["alertTest"] = value.clone()
            } else {
                *test = None
            }
        }
        feed.incidents.attach(&mut frame, control);
        frame
    }
}
#[derive(Deserialize)]
pub struct Cursor {
    since: Option<u64>,
}
pub async fn get(State(app): State<Arc<App>>, Query(q): Query<Cursor>) -> Response {
    let b = app.layouts.book.lock().unwrap();
    if q.since == Some(b.revision) {
        return StatusCode::NO_CONTENT.into_response();
    }
    Json(&*b).into_response()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    key: String,
    revision: u64,
    value: Value,
}
fn alert(id: &str) -> Option<&'static Value> {
    DECK["alerts"].as_array()?.iter().find(|a| a["id"] == id)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    id: String,
    percent: u8,
}
pub async fn preview(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(p): Json<Preview>,
) -> StatusCode {
    if !access.control {
        return StatusCode::FORBIDDEN;
    }
    if !p.id.is_empty() && (alert(&p.id).is_none() || p.percent > 100) {
        return StatusCode::BAD_REQUEST;
    }
    let mut test = app.layouts.preview.lock().unwrap();
    *test = if p.id.is_empty() {
        None
    } else {
        let run = format!("{:016x}", rand::random::<u64>());
        Some((
            std::time::Instant::now(),
            json!({"id":p.id,"percent":p.percent,"run":run}),
        ))
    };
    StatusCode::NO_CONTENT
}
/// Newest change among the files of the pages, in seconds. It marks the build
/// that is being served. Both pages stay open for hours: each learns its own
/// mark from its start page (`start` below), compares it with the one in
/// every frame, and loads the new files when the two differ.
pub fn ui_stamp() -> u64 {
    static CACHE: crate::keep::Mutex<Option<(std::time::Instant, u64)>> =
        crate::keep::Mutex::new(None);
    let mut cache = CACHE.lock().unwrap();
    if let Some((at, stamp)) = *cache
        && at.elapsed().as_secs() < 5
    {
        return stamp;
    }
    // Every file beside the start pages, so that a new script needs no line
    // here. The build's own folder below changes only with index.html.
    let stamp = fs::read_dir("dist")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| {
            let about = file.metadata().ok().filter(|m| m.is_file())?;
            about.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()
        })
        .map(|age| age.as_secs())
        .max()
        .unwrap_or(0);
    *cache = Some((std::time::Instant::now(), stamp));
    stamp
}
/// The file a path of a start page is read from.
pub fn start_page(path: &str) -> Option<&'static str> {
    match path {
        "/" | "/index.html" => Some("index.html"),
        "/ipad.html" => Some("ipad.html"),
        _ => None,
    }
}
/// A start page as it is sent: with the mark of the build in it, and with
/// that mark on the address of every script and style it asks for.
///
/// A browser that brings a tab back from what it kept (after a long sleep,
/// or with its Back button) does not ask whether its copies still hold. A
/// start page it kept would then run old files against a new server and
/// never learn of it. So the start page itself is never kept, and because
/// the addresses in it change with every build, what a browser kept under
/// the old ones is not used for the new build.
pub fn start(name: &str) -> Option<Response> {
    let page = fs::read_to_string(format!("dist/{name}")).ok()?;
    let head = [
        (axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (axum::http::header::CACHE_CONTROL, "no-store"),
    ];
    Some((head, marked(&page, ui_stamp())).into_response())
}
fn marked(page: &str, stamp: u64) -> String {
    let mut out = String::with_capacity(page.len() + 2048);
    let mut rest = page;
    // `src="/deck.js"` and `href="/deck.css"`. The build's own files under
    // /assets/ are named after their content, and /build.js is never kept.
    while let Some(at) = ["src=\"/", "href=\"/"].iter().filter_map(|k| rest.find(k).map(|i| i + k.len() - 1)).min() {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let end = from.find('"').unwrap_or(from.len());
        let (address, after) = from.split_at(end);
        out.push_str(address);
        let ours = (address.ends_with(".js") || address.ends_with(".css"))
            && !address.starts_with("/assets/")
            && address != "/build.js";
        if ours {
            out.push_str(&format!("?v={stamp}"));
        }
        rest = after;
    }
    out.push_str(rest);
    match out.find("<head>") {
        Some(at) => {
            out.insert_str(at + "<head>".len(), &format!("<meta name=\"dd-ui\" content=\"{stamp}\" />"));
            out
        }
        None => out,
    }
}
pub async fn snapshot(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
) -> Json<Value> {
    let mut frame = app.layouts.frame(&app.feed, access.control);
    if access.guest() {
        crate::parts::for_guest(&mut frame);
    }
    frame["ui"] = json!(ui_stamp());
    Json(frame)
}
fn valid(key: &str, v: &Value) -> bool {
    if let Some(id) = key.strip_prefix("alert.") {
        let Some(def) = alert(id) else { return false };
        return v.as_object().is_some_and(|o| o.len() == 4)
            && v["enabled"].is_boolean()
            && v["expand"].is_boolean()
            && (v["expand"] == false || def["expand"] == true)
            && (if def["limit"].is_null() {
                v.get("limit") == Some(&Value::Null)
            } else {
                matches!(v["limit"].as_u64(), Some(1..=100))
            })
            && v["color"].as_str().is_some_and(|s| {
                s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|x| x.is_ascii_hexdigit())
            });
    }
    if key.len() > 180 || key.chars().any(char::is_control) {
        return false;
    }
    if let Some(model) = key.strip_prefix("board.") {
        if model.is_empty() {
            return false;
        }
        if v.is_null() {
            return true;
        }
        // Panel ids as the laptop numbers them. 13 is the flight log.
        let ids = |x: &Value| {
            x.as_array().is_some_and(|a| {
                a.len() <= 14 && a.iter().all(|n| matches!(n.as_u64(), Some(0..=13)))
            })
        };
        return v.as_object().is_some_and(|o| o.len() == 4)
            && matches!(
                v["layout"].as_str(),
                Some("Flight" | "Industrial" | "Combat" | "Tablet")
            )
            && ids(&v["order"])
            && ids(&v["hidden"])
            && v["sizes"].as_object().is_some_and(|o| {
                o.len() <= 14
                    && o.iter().all(|(k, s)| {
                        k.parse::<u8>().is_ok_and(|id| id < 14)
                            && s.as_object().is_some_and(|size| {
                                size.iter().all(|(name, n)| match name.as_str() {
                                    "width" => matches!(n.as_u64(), Some(3..=12)),
                                    "height" => matches!(n.as_u64(), Some(156..=960)),
                                    _ => false,
                                })
                            })
                    })
            });
    }
    let key = key.strip_prefix("laptop.").unwrap_or(key);
    if key.starts_with("use.") {
        return key.len() > 4 && v.is_boolean();
    }
    let Some((model, page)) = key.rsplit_once('.') else {
        return false;
    };
    let foot = matches!(page, "On foot" | "Emotes");
    if model.is_empty() || !DECK["pages"][page].is_array() || (foot && model != "common") {
        return false;
    }
    let Some(items) = v.as_array() else {
        return false;
    };
    items.len() <= 60
        && items.iter().all(|item| {
            let Some(id) = item["id"].as_str() else {
                return false;
            };
            let spec = &DECK["catalog"][id];
            if !spec.is_object() || (spec["foot"] == true) != foot {
                return false;
            }
            item.as_object().is_some_and(|fields| {
                fields.iter().all(|(k, v)| match k.as_str() {
                    "id" => true,
                    "w" => matches!(v.as_u64(), Some(1..=5)),
                    "h" => matches!(v.as_u64(), Some(1..=3)),
                    "color" => matches!(
                        v.as_str(),
                        Some(
                            "Auto"
                                | "cyan"
                                | "mint"
                                | "gold"
                                | "violet"
                                | "white"
                                | "coral"
                                | "blue"
                        )
                    ),
                    "style" => matches!(v.as_str(), Some("both" | "large")),
                    "icon" => v.as_str().is_some_and(|s| {
                        s.len() <= 32 && s.bytes().all(|c| c.is_ascii_alphabetic())
                    }),
                    "label" => v.as_str().is_some_and(|s| {
                        s.chars().count() <= 25 && !s.chars().any(char::is_control)
                    }),
                    _ => false,
                })
            })
        })
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(e): Json<Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if !valid(&e.key, &e.value) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let layouts = &app.layouts;
    let mut b = layouts.book.lock().unwrap();
    if b.entries.get(&e.key).map_or(0, |x| x.revision) != e.revision {
        return Err(StatusCode::CONFLICT);
    }
    if b.entries.len() >= 2048 && !b.entries.contains_key(&e.key) {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let revision = b.revision + 1;
    let prior = b.entries.insert(
        e.key.clone(),
        Entry {
            revision,
            value: e.value,
        },
    );
    b.revision = revision;
    let tmp = format!("{}.tmp", layouts.path);
    if fs::create_dir_all(".local")
        .and_then(|_| fs::write(&tmp, serde_json::to_vec(&*b)?))
        .and_then(|_| fs::rename(&tmp, &layouts.path))
        .is_err()
    {
        b.revision -= 1;
        if let Some(old) = prior {
            b.entries.insert(e.key, old);
        } else {
            b.entries.remove(&e.key);
        }
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    Ok(Json(json!({"revision":revision})))
}
#[test]
fn alert_validation() {
    let mut setting = json!({"enabled":true,"limit":43,"expand":true,"color":"#ad415f"});
    assert!(valid("alert.personal", &setting));
    assert!(!valid("alert.missile", &setting));
    setting["limit"] = json!(101);
    assert!(!valid("alert.hull", &setting));
    setting["limit"] = json!(42);
    setting["color"] = json!("url(x)");
    assert!(!valid("alert.hull", &setting));
}
#[test]
fn layout_scope() {
    let mut board = json!({"layout":"Flight","order":[1,0],"hidden":[],"sizes":{"1":{"width":5}}});
    assert!(valid("board.ARGO", &board));
    board["sizes"]["1"]["width"] = json!(20);
    assert!(!valid("board.ARGO", &board));
    board["sizes"]["1"]["width"] = json!(5);
    board["order"] = json!([1, 0, 13]);
    assert!(valid("board.ARGO", &board));
    board["order"] = json!([1, 0, 14]);
    assert!(!valid("board.ARGO", &board));
    assert!(valid("laptop.use.ARGO", &json!(true)));
    assert!(valid("laptop.common.On foot", &json!([{"id":"mobiglas"}])));
    assert!(valid("common.On foot", &json!([{"id":"mobiglas","w":2}])));
    assert!(!valid("common.Flight", &json!([{"id":"mobiglas"}])));
    assert!(!valid("common.SCM", &json!([{"id":"v_lights","h":999}])));
    assert!(!valid("keysEnabled", &json!(true)));
    assert!(!valid(
        "common.Scan",
        &json!([{"id":"v_lights","macro":true}])
    ));
}
#[test]
fn a_start_page_names_its_build() {
    let page = concat!(
        "<!doctype html><html><head><meta charset=\"utf-8\" />",
        "<script src=\"/build.js\"></script><script src=\"/version.js\"></script>",
        "<link rel=\"stylesheet\" href=\"/deck.css\" />",
        "<link rel=\"stylesheet\" crossorigin href=\"/assets/index-AbC1.css\">",
        "<script type=\"module\" crossorigin src=\"/assets/index-AbC1.js\"></script>",
        "<link rel=\"icon\" href=\"/icon.png\" /></head>",
        "<body><a href=\"/about.html\">About</a><script src=\"/ipad.js\"></script></body></html>",
    );
    let sent = marked(page, 1767000000);
    assert!(sent.contains("<head><meta name=\"dd-ui\" content=\"1767000000\" /><meta charset"));
    for with in ["src=\"/version.js?v=1767000000\"", "href=\"/deck.css?v=1767000000\"", "src=\"/ipad.js?v=1767000000\""] {
        assert!(sent.contains(with), "{with}");
    }
    // Never kept, named after its content, or not a script or a style.
    for plain in [
        "src=\"/build.js\"",
        "href=\"/assets/index-AbC1.css\"",
        "src=\"/assets/index-AbC1.js\"",
        "href=\"/icon.png\"",
        "href=\"/about.html\"",
    ] {
        assert!(sent.contains(plain), "{plain}");
    }
    // Nothing else changes, and a page marked twice would not be marked twice.
    assert_eq!(sent.replace("?v=1767000000", "").replace("<meta name=\"dd-ui\" content=\"1767000000\" />", ""), page);
    assert_eq!(marked(&sent, 5).matches("?v=").count(), 3);
    assert_eq!(start_page("/"), Some("index.html"));
    assert_eq!(start_page("/ipad.html"), Some("ipad.html"));
    assert_eq!(start_page("/ipad.js"), None);
}
